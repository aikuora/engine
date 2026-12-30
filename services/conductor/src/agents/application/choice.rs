//! One tool the model chose: kept as a durable call once its answer is recorded, then run as any
//! tool call is, through governance's Grant and, for a write, its approval, which only a person
//! gives through the platform API: the loop has no way to one. A screen the model shows runs nothing:
//! it is checked, and kept for the person or refused. A script the model wrote is kept and
//! run the same way, each tool it calls decided as such a call. A turn whose tool call waits for its
//! run lets go of it and holds no process; the run's end queues it again.

use protocol::{Choice, Finish};

use super::super::domain::{
    AnswerTree, Event, Ran, Shows, ToolStep, origin, runnable, script_of, script_tools,
};
use super::super::ports::{Clock, Models, ToolRun, TurnError};
use super::turn::Turn;
use super::{Loop, Modules, Stores};
use crate::runs::RUN_SCRIPT;
use crate::trees::{FIRST_VERSION, SHOW, message, text};

/// What the model chose as a step: a tool, or a script of its own.
#[derive(Clone, Copy)]
enum Chosen<'a> {
    Tool(&'a Choice),
    Script(&'a str),
}

impl<'a> Chosen<'a> {
    /// `choice` as `turn` takes it: a script only from an agent that writes them, or one an earlier
    /// take-up kept.
    fn of(turn: &Turn<'_>, id: &str, choice: &'a Choice) -> Self {
        let offered = turn.scripts && turn.offers(RUN_SCRIPT);
        let script = choice.tool == RUN_SCRIPT && (offered || turn.kept_script(id));
        match script_of(&choice.input) {
            Some(text) if script => Self::Script(text),
            _ => Self::Tool(choice),
        }
    }

    fn event(self, id: &str) -> Event {
        let tool_call_id = id.to_owned();
        match self {
            Self::Tool(choice) => Event::ToolCall {
                tool_call_id,
                tool: choice.tool.clone(),
                input: choice.input.clone(),
            },
            Self::Script(text) => Event::Script {
                tool_call_id,
                text: text.to_owned(),
            },
        }
    }

    fn ended(self, id: &str, ran: &Ran) -> Event {
        match self {
            Self::Tool(_) => ran.event(id),
            Self::Script(_) => ran.script_event(id),
        }
    }

    fn tool(self) -> &'a str {
        match self {
            Self::Tool(choice) => &choice.tool,
            Self::Script(_) => RUN_SCRIPT,
        }
    }

    /// Why `turn` runs none of it, if it does not.
    fn refused(self, turn: &Turn<'_>) -> Option<Ran> {
        let Self::Tool(choice) = self else {
            return None;
        };
        if !turn.offers(&choice.tool) {
            return Some(Ran::not_offered(&choice.tool));
        }
        let script = turn.scripts && choice.tool == RUN_SCRIPT;
        (script || !runnable(&choice.input)).then(Ran::invalid_input)
    }

    /// What it gives the model once its run ended: its output or error, or that the person who asked
    /// rejected a call of it or let its approval expire; `None` while it goes on.
    fn ran(self, run: &ToolRun) -> Option<Ran> {
        Some(match (run, self) {
            (ToolRun::Going, _) => return None,
            (ToolRun::Ended { succeeded, output }, Self::Tool(_)) => {
                Ran::ended(*succeeded, output.as_deref())
            }
            (ToolRun::Diverged { output }, Self::Tool(_)) => Ran::ended(false, output.as_deref()),
            (ToolRun::Ended { succeeded, output }, Self::Script(_)) => {
                Ran::script_ended(*succeeded, output.as_deref())
            }
            (ToolRun::Diverged { .. }, Self::Script(_)) => Ran::diverged(),
            (ToolRun::Rejected, _) => Ran::rejected(self.tool()),
            (ToolRun::Expired, _) => Ran::expired(self.tool()),
        })
    }
}

impl<S: Stores, P: Modules, M: Models, C: Clock> Loop<'_, S, P, M, C> {
    /// What the tool chosen as `step` gave, or `None` once the turn waits for its run.
    pub(super) async fn choose(
        &self,
        turn: &Turn<'_>,
        step: ToolStep,
        choice: &Choice,
    ) -> Result<Option<Ran>, TurnError> {
        let id = step.to_string();
        if let Some(ran) = turn.kept_result(&id) {
            return Ok(Some(ran));
        }
        if let Some(shows) = turn
            .shows
            .as_ref()
            .filter(|_| choice.tool == SHOW && turn.offers(SHOW))
        {
            return self.show(turn, step, (shows, choice)).await.map(Some);
        }
        let chosen = Chosen::of(turn, &id, choice);
        self.keep(turn, &step, &chosen.event(&id)).await?;
        let ran = match chosen.refused(turn) {
            Some(refused) => refused,
            None => match self.run(turn, step, chosen).await? {
                Some(ran) => ran,
                None => return Ok(None),
            },
        };
        self.keep(turn, &step, &chosen.ended(&id, &ran)).await?;
        Ok(Some(ran))
    }

    /// Answers the person with the screen `choice` says, whole and at once, as text and as its tree in
    /// one event, or refuses it, which only the model is told why: what it gives the model.
    async fn show(
        &self,
        turn: &Turn<'_>,
        step: ToolStep,
        (shows, choice): (&Shows, &Choice),
    ) -> Result<Ran, TurnError> {
        let tool_call_id = step.to_string();
        let tree_id = self.store.tree_id(turn.held).await?;
        let drawn = self
            .platform
            .screen(&shows.components, &choice.input)
            .await
            .and_then(|screen| Ok((message(&screen, &tree_id, &shows.catalog)?, text(&screen))));
        let event = match drawn {
            Ok((message, text)) => Event::Answer {
                text,
                finish: Finish::ToolCalls.as_str().to_owned(),
                tree: Some(AnswerTree {
                    id: tree_id,
                    version: FIRST_VERSION,
                    message,
                    tool_call_id,
                }),
            },
            Err(refused) => Event::tree_refused(tool_call_id, &refused),
        };
        self.keep(turn, &step, &event).await?;
        Ok(Ran::of_event(&event).map_or_else(Ran::shown, |(_, ran)| ran))
    }

    /// The run of what was chosen, asked for once: what it gave once it ended, or `None` once the
    /// turn let go of itself to wait for it.
    async fn run(
        &self,
        turn: &Turn<'_>,
        step: ToolStep,
        chosen: Chosen<'_>,
    ) -> Result<Option<Ran>, TurnError> {
        let Some(run) = self.request(turn, &step, chosen).await? else {
            return Ok(Some(Ran::no_grant(chosen.tool())));
        };
        match run {
            ToolRun::Going => self.wait(turn, step, chosen).await,
            ended => Ok(chosen.ran(&ended)),
        }
    }

    async fn request(
        &self,
        turn: &Turn<'_>,
        step: &ToolStep,
        chosen: Chosen<'_>,
    ) -> Result<Option<ToolRun>, TurnError> {
        let (project, asked) = (&turn.held.project, (&turn.held.session, step));
        Ok(match chosen {
            Chosen::Tool(choice) => {
                let call = (choice.tool.as_str(), &choice.input);
                self.platform.request(project, call, asked).await?
            }
            Chosen::Script(text) => {
                let mut tools = script_tools(&turn.offered);
                tools.retain(|tool| turn.shows.is_none() || tool.name != SHOW);
                let script = (text, tools.as_slice());
                self.platform.request_script(project, script, asked).await?
            }
        })
    }

    /// Lets the turn go until the run `step` started ends, unless it ended already, in which case
    /// what it gave.
    async fn wait(
        &self,
        turn: &Turn<'_>,
        step: ToolStep,
        chosen: Chosen<'_>,
    ) -> Result<Option<Ran>, TurnError> {
        if self.store.release(turn.held, &step).await? {
            return Ok(None);
        }
        match self.request(turn, &step, chosen).await? {
            Some(ToolRun::Going) | None => Err(TurnError::Lost),
            Some(ended) => Ok(chosen.ran(&ended)),
        }
    }

    async fn keep(&self, turn: &Turn<'_>, step: &ToolStep, event: &Event) -> Result<(), TurnError> {
        let origin = origin(step, event.kind());
        self.store
            .append(turn.held, (turn.number, &origin), event)
            .await
    }
}
