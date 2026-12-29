//! One selection popup per document. No document handles or paths cross the
//! provider boundary, and only the foreground request can populate the cache.
use crate::Event;
use anyhow::Result;
use std::{collections::VecDeque, sync::Arc};
use tokio::{sync::mpsc, task::JoinSet};

#[derive(Clone, PartialEq, Eq)]
pub struct Input {
    pub text: Arc<str>,
    pub profile: &'static str,
    pub source: &'static str,
    pub target: &'static str,
}

pub trait TranslationProvider: Send + Sync + 'static {
    fn translate(&self, input: &Input) -> impl Future<Output = Result<String>> + Send;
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

pub(super) async fn serve(
    provider: impl TranslationProvider,
    mut requests: mpsc::Receiver<TranslateSelection>,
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
            let result = provider.translate(&job.input).await;
            let _ = events
                .send((job.id.session, Event::SelectionTranslated(job.id, result)))
                .await;
        });
    }
}

#[derive(Default)]
pub enum State {
    #[default]
    Closed,
    Pending(TranslateSelection),
    Ready(Arc<str>),
    Failed,
}

#[derive(Default)]
pub struct SelectionTranslation {
    state: State,
    serial: u64,
    cache: VecDeque<(Input, Arc<str>)>,
}

impl SelectionTranslation {
    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn dismiss(&mut self) {
        self.state = State::Closed;
    }

    /// Called for a completed selection or a retry. A cache hit needs no command.
    pub fn begin(
        &mut self,
        session: u64,
        revision: u64,
        input: Input,
    ) -> Option<TranslateSelection> {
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
        let job = TranslateSelection { id, input };
        self.state = State::Pending(job.clone());
        Some(job)
    }

    pub fn finish(&mut self, id: RequestId, result: Option<String>) -> bool {
        let State::Pending(job) = &self.state else {
            return false;
        };
        if job.id != id {
            return false;
        }
        if let Some(text) = result.filter(|s| !s.trim().is_empty()) {
            let text: Arc<str> = text.into();
            // Keep at most 32 small entries (1 MiB of text) in this session.
            if job.input.text.len() + text.len() <= 32 * 1024 {
                if self.cache.len() == 32 {
                    self.cache.pop_front();
                }
                self.cache.push_back((job.input.clone(), text.clone()));
            }
            self.state = State::Ready(text);
        } else {
            self.state = State::Failed;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(text: &str) -> Input {
        Input {
            text: text.into(),
            profile: "demo",
            source: "auto",
            target: "zh",
        }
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
            assert!(!popup.finish(stale, Some("stale".into())));
        }
        assert!(popup.finish(b.id, Some("乙".into())));
        assert!(!popup.finish(a.id, Some("甲".into())));
        assert!(matches!(popup.state(), State::Ready(s) if **s == *"乙"));
        let retry = popup.begin(1, 3, input("A")).unwrap();
        popup.dismiss();
        assert!(!popup.finish(retry.id, Some("甲".into())));
        assert!(matches!(popup.state(), State::Closed));
    }

    #[test]
    fn failures_are_retryable_and_cache_matches_the_complete_input() {
        let mut popup = SelectionTranslation::default();
        assert!(popup.begin(1, 1, input("  ")).is_none());
        let first = popup.begin(1, 1, input("A")).unwrap();
        assert!(popup.finish(first.id, Some(" ".into())));
        assert!(matches!(popup.state(), State::Failed));
        let second = popup.begin(1, 1, input("A")).unwrap();
        assert!(!popup.finish(first.id, None));
        assert!(popup.finish(second.id, Some("甲".into())));
        popup.dismiss();
        assert!(popup.begin(1, 2, input("A")).is_none());
        assert!(matches!(popup.state(), State::Ready(_)));
        assert!(
            popup
                .begin(
                    1,
                    2,
                    Input {
                        target: "en",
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
                        profile: "other",
                        ..input("A")
                    }
                )
                .is_some()
        );
    }
}
