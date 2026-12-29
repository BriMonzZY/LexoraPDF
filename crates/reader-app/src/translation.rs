//! One selection popup per document. No document handles or paths cross the
//! provider boundary, and only the foreground request can populate the cache.
use crate::{
    Event,
    settings::{Profile, Settings},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinSet,
};
use zeroize::Zeroizing;

#[derive(Clone, PartialEq, Eq)]
pub struct Input {
    pub text: Arc<str>,
    pub profile: Arc<Profile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Busy,
    MissingKey,
    Network,
    Timeout,
    Redirect,
    Auth,
    Quota,
    Model,
    RateLimited,
    TooLong,
    InvalidRequest,
    Service,
    InvalidResponse,
    Refused,
    Truncated,
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Busy => "服务繁忙，请稍后重试。",
            Self::MissingKey => "请在翻译设置中配置 API Key。",
            Self::Network => "连接失败，请检查网络、服务地址和 HTTPS 证书。",
            Self::Timeout => "请求超时，服务商可能已计费。请确认后再重试。",
            Self::Redirect => "已阻止重定向，请确认服务的最终地址。",
            Self::Auth => "认证失败，请检查 API Key 和模型访问权限。",
            Self::Quota => "账户余额或配额不足，请检查服务商账户。",
            Self::Model => "模型或接口不存在，请检查模型名称和服务地址。",
            Self::RateLimited => "请求过于频繁，请稍后重试。",
            Self::TooLong => "选文过长，请缩短选区后重试。",
            Self::InvalidRequest => "服务拒绝请求，请检查模型名称和接口兼容性。",
            Self::Service => "翻译服务暂时不可用，请稍后重试。",
            Self::InvalidResponse => "服务返回的译文为空或格式异常。",
            Self::Refused => "模型拒绝翻译这段内容。",
            Self::Truncated => "译文被截断，请缩短选区后重试。",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

pub struct Output {
    pub text: String,
    pub usage: Usage,
}

pub type Response = Result<Output, Failure>;

pub trait TranslationProvider: Send + Sync + 'static {
    fn translate(&self, input: &Input, key: &str) -> impl Future<Output = Response> + Send;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestId {
    pub session: u64,
    pub revision: u64,
    pub request: u64,
}

#[derive(Clone)]
pub struct TranslateSelection {
    pub id: RequestId,
    pub input: Input,
}

pub struct Translator(pub(super) mpsc::Sender<Request>);

pub(super) enum Request {
    Selection(Weak<TranslateSelection>, Arc<Zeroizing<String>>),
    Test(
        Input,
        Arc<Zeroizing<String>>,
        oneshot::Sender<Result<Duration, Failure>>,
    ),
}

impl Translator {
    pub fn selection(
        &self,
        job: &Arc<TranslateSelection>,
        settings: &Settings,
    ) -> Result<(), Failure> {
        if job.input.profile != *settings.profile() {
            return Err(Failure::MissingKey);
        }
        let key = settings.key.clone().ok_or(Failure::MissingKey)?;
        self.0
            .try_send(Request::Selection(Arc::downgrade(job), key))
            .map_err(|_| Failure::Busy)
    }

    pub fn test(
        &self,
        settings: &Settings,
    ) -> impl Future<Output = Result<Duration, Failure>> + use<> {
        let sender = self.0.clone();
        let key = settings.key.clone();
        let input = Input {
            text: "Hello, world!".into(),
            profile: settings.profile().clone(),
        };
        async move {
            let (tx, rx) = oneshot::channel();
            sender
                .try_send(Request::Test(input, key.ok_or(Failure::MissingKey)?, tx))
                .map_err(|_| Failure::Busy)?;
            rx.await.unwrap_or(Err(Failure::Busy))
        }
    }
}

pub(super) async fn serve(
    provider: impl TranslationProvider,
    mut requests: mpsc::Receiver<Request>,
    events: mpsc::Sender<(u64, Event)>,
) {
    let provider = Arc::new(provider);
    let mut tasks = JoinSet::new();
    while let Some(job) = requests.recv().await {
        // A slow earlier selection should not hold up the next one.
        if tasks.len() >= 2 {
            tasks.join_next().await;
        }
        let provider = provider.clone();
        let events = events.clone();
        tasks.spawn(async move {
            match job {
                Request::Selection(job, key) => {
                    // The popup may have closed while both request slots were in use.
                    let Some(job) = job.upgrade() else {
                        return;
                    };
                    let result = provider.translate(&job.input, &key).await;
                    let _ = events
                        .send((job.id.session, Event::SelectionTranslated(job.id, result)))
                        .await;
                }
                Request::Test(input, key, mut reply) => {
                    // Time the provider call, excluding queueing and UI scheduling.
                    let started = Instant::now();
                    tokio::select! {
                        biased;
                        _ = reply.closed() => {}
                        result = provider.translate(&input, &key) => {
                            let _ = reply.send(result.map(|_| started.elapsed()));
                        }
                    }
                }
            }
        });
    }
}

#[derive(Default)]
pub enum State {
    #[default]
    Closed,
    Pending(Arc<TranslateSelection>),
    Ready(Arc<str>),
    Failed(Failure),
}

#[derive(Default)]
pub struct SelectionTranslation {
    state: State,
    serial: u64,
    cache: VecDeque<(Input, Arc<str>)>,
    pub usage: Usage,
}

impl SelectionTranslation {
    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn dismiss(&mut self) {
        self.state = State::Closed;
        self.usage = Usage::default();
    }

    pub fn clear(&mut self) {
        self.dismiss();
        self.cache.clear();
    }

    /// Called for a completed selection or a retry. A cache hit needs no command.
    pub fn begin(
        &mut self,
        session: u64,
        revision: u64,
        input: Input,
    ) -> Option<Arc<TranslateSelection>> {
        self.usage = Usage::default();
        if input.text.trim().is_empty() {
            self.dismiss();
            return None;
        }
        if let Some((_, result)) = self.cache.iter().find(|(key, _)| key == &input) {
            self.state = State::Ready(result.clone());
            return None;
        }
        self.serial += 1;
        let id = RequestId {
            session,
            revision,
            request: self.serial,
        };
        let job = Arc::new(TranslateSelection { id, input });
        self.state = State::Pending(job.clone());
        Some(job)
    }

    pub fn finish(&mut self, id: RequestId, result: Response) -> bool {
        let State::Pending(job) = &self.state else {
            return false;
        };
        if job.id != id {
            return false;
        }
        let output = match result {
            Ok(output) if !output.text.trim().is_empty() => output,
            other => {
                self.state = State::Failed(other.err().unwrap_or(Failure::InvalidResponse));
                return true;
            }
        };
        self.usage = output.usage;
        let text: Arc<str> = output.text.into();
        // Keep at most 32 small entries (1 MiB of text) in this session.
        if job.input.text.len() + text.len() <= 32 * 1024 {
            if self.cache.len() == 32 {
                self.cache.pop_front();
            }
            self.cache.push_back((job.input.clone(), text.clone()));
        }
        self.state = State::Ready(text);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(text: &str) -> Input {
        Input {
            text: text.into(),
            profile: Arc::default(),
        }
    }

    fn ok(text: &str) -> Response {
        Ok(Output {
            text: text.into(),
            usage: Usage::default(),
        })
    }

    #[tokio::test]
    async fn queued_selection_must_still_be_open_and_match_the_active_profile() {
        struct Probe(mpsc::Sender<Arc<str>>);
        impl TranslationProvider for Probe {
            async fn translate(&self, input: &Input, _: &str) -> Response {
                self.0.send(input.text.clone()).await.unwrap();
                ok("译文")
            }
        }

        let settings = Settings::default()
            .edit(
                Profile::default(),
                crate::settings::DEFAULT_FONT_SIZE,
                "unit-secret".into(),
                false,
            )
            .unwrap();
        let (sender, requests) = mpsc::channel(2);
        let translator = Translator(sender);
        let mut popup = SelectionTranslation::default();
        let a = popup.begin(1, 1, input("A")).unwrap();
        assert_eq!(
            translator.selection(&a, &Settings::default()),
            Err(Failure::MissingKey)
        );
        let other = settings
            .edit(
                Profile {
                    model: "other".into(),
                    ..Profile::default()
                },
                crate::settings::DEFAULT_FONT_SIZE,
                String::new(),
                false,
            )
            .unwrap();
        assert_eq!(translator.selection(&a, &other), Err(Failure::MissingKey));
        translator.selection(&a, &settings).unwrap();
        drop(a);
        popup.dismiss();
        let b = popup.begin(1, 2, input("B")).unwrap();
        translator.selection(&b, &settings).unwrap();
        let (events, mut updates) = mpsc::channel(2);
        let (tx, mut calls) = mpsc::channel(2);
        let service = tokio::spawn(serve(Probe(tx), requests, events));
        let (_, Event::SelectionTranslated(id, response)) = updates.recv().await.unwrap() else {
            panic!()
        };
        assert_eq!(id, b.id);
        assert!(popup.finish(id, response));
        assert!(popup.begin(1, 3, input("B")).is_none());
        translator.test(&settings).await.unwrap();
        assert_eq!(&*calls.recv().await.unwrap(), "B");
        assert_eq!(&*calls.recv().await.unwrap(), "Hello, world!");
        assert!(calls.try_recv().is_err());
        drop(translator);
        service.await.unwrap();
    }

    #[test]
    fn late_results_and_dismissed_requests_cannot_replace_or_cache_a_translation() {
        let mut popup = SelectionTranslation::default();
        let a = popup.begin(1, 1, input("A")).unwrap();
        popup.dismiss();
        let b = popup.begin(1, 2, input("B")).unwrap();
        for stale in [
            a.id,
            RequestId { session: 0, ..b.id },
            RequestId {
                revision: 1,
                ..b.id
            },
            RequestId { request: 0, ..b.id },
        ] {
            assert!(!popup.finish(stale, ok("stale")));
        }
        assert!(popup.finish(b.id, ok("乙")));
        assert!(!popup.finish(a.id, ok("甲")));
        assert!(matches!(popup.state(), State::Ready(s) if **s == *"乙"));
        let retry = popup.begin(1, 3, input("A")).unwrap();
        popup.dismiss();
        assert!(!popup.finish(retry.id, ok("甲")));
        assert!(matches!(popup.state(), State::Closed));
    }

    #[test]
    fn failures_are_retryable_and_cache_matches_the_complete_input() {
        let mut popup = SelectionTranslation::default();
        assert!(popup.begin(1, 1, input("  ")).is_none());
        let first = popup.begin(1, 1, input("A")).unwrap();
        assert!(popup.finish(first.id, ok(" ")));
        assert!(matches!(
            popup.state(),
            State::Failed(Failure::InvalidResponse)
        ));
        let second = popup.begin(1, 1, input("A")).unwrap();
        assert!(!popup.finish(first.id, Err(Failure::Auth)));
        assert!(popup.finish(second.id, ok("甲")));
        popup.dismiss();
        assert!(popup.begin(1, 2, input("A")).is_none());
        assert!(matches!(popup.state(), State::Ready(_)));
        let mut edited = input("A");
        Arc::make_mut(&mut edited.profile).prompt = "保留所有英文缩写。".into();
        assert!(popup.begin(1, 2, edited).is_some());
        assert!(
            popup
                .begin(
                    1,
                    2,
                    Input {
                        profile: Arc::new(Profile {
                            target: "en".into(),
                            ..Profile::default()
                        }),
                        ..input("A")
                    }
                )
                .is_some()
        );
        assert!(
            popup
                .begin(
                    1,
                    2,
                    Input {
                        profile: Arc::new(Profile {
                            model: "other".into(),
                            ..Profile::default()
                        }),
                        ..input("A")
                    }
                )
                .is_some()
        );
    }
}
