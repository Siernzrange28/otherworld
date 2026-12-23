//! The demo (`--demo`): three made-up computers and a day at work that repeats every two minutes.
//!
//! Every moment is worked out from the clock, so two hubs show the same, and a test can look at any second of it. No name in
//! here belongs to a real person, computer or project.

use crate::model::{AgentActivity, AgentRecord, AgentState, FleetState, MachineMetrics, Why};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoProfile {
    /// The whole script: somebody asks and gets an answer, somebody finishes, somebody fails and tries again.
    Active,
    /// One fixed moment in which nobody waits.
    Calm,
    /// One fixed moment in which somebody waits and the third computer has gone quiet.
    Stale,
}

/// Id and label of the computer the demo pretends to run on.
pub const HUB: (&str, &str) = ("studio-mac", "Studio Mac");

const LOOP_S: u64 = 120;
/// Nobody waits, one chat is finished, one has failed.
const CALM_AT_S: u64 = 38;
/// The same, and one chat has asked something.
const STALE_AT_S: u64 = 55;

/// From this second of the loop on.
struct Step(u64, AgentState, Option<Why>, AgentActivity, &'static str);

struct Actor {
    id: &'static str,
    name: &'static str,
    project: &'static str,
    provider: &'static str,
    model: &'static str,
    runs: u32,
    cost_usd: f64,
    /// How long before midnight the chat began. It never changes, so its house stays where it is.
    began_s: u64,
    open_cmd: &'static str,
    steps: &'static [Step],
}

use AgentActivity::{Edit, Other, Read, Run, Talk, Think, Web};
use AgentState::{Done, Failed, Idle, Needs, Working};

const STUDIO_MAC: &[Actor] = &[
    Actor {
        id: "demo-mac-1",
        name: "Auth migration",
        project: "web-api",
        provider: "claude",
        model: "Sonnet",
        runs: 142,
        cost_usd: 1.84,
        began_s: 9_400,
        open_cmd: "cd '/projects/web-api' && claude --resume demo-auth-migration",
        steps: &[
            Step(0, Working, None, Edit, "Moving the session table"),
            Step(20, Working, None, Run, "Running the integration tests"),
            Step(
                44,
                Needs,
                Some(Why::Question),
                Talk,
                "Keep the old sessions, or sign everybody out?",
            ),
            Step(68, Working, None, Think, "Keeping the old sessions"),
            Step(76, Working, None, Edit, "Writing the migration"),
            Step(104, Working, None, Run, "Running the integration tests"),
        ],
    },
    Actor {
        id: "demo-mac-2",
        name: "Shader renderer",
        project: "canvas-kit",
        provider: "codex",
        model: "Codex",
        runs: 46,
        cost_usd: 0.72,
        began_s: 7_300,
        open_cmd: "",
        steps: &[
            Step(0, Working, None, Think, "Thinking about the sprite cache"),
            Step(14, Working, None, Edit, "Editing the sprite cache"),
            Step(52, Working, None, Run, "Building"),
            Step(70, Working, None, Read, "Reading the build log"),
            Step(82, Working, None, Edit, "Editing the sprite cache"),
        ],
    },
    Actor {
        id: "demo-mac-3",
        name: "Docs polish",
        project: "web-api",
        provider: "gemini",
        model: "Gemini",
        runs: 14,
        cost_usd: 0.19,
        began_s: 5_100,
        open_cmd: "",
        steps: &[
            Step(0, Working, None, Edit, "Updating the quickstart"),
            Step(18, Working, None, Talk, "Writing a summary"),
            Step(26, Done, None, Talk, "The quickstart is up to date"),
            Step(98, Working, None, Read, "Reading the changelog"),
            Step(110, Working, None, Edit, "Updating the quickstart"),
        ],
    },
];

const DEV_LINUX: &[Actor] = &[
    Actor {
        id: "demo-lin-1",
        name: "Queue benchmark",
        project: "fast-store",
        provider: "claude",
        model: "Opus",
        runs: 118,
        cost_usd: 2.35,
        began_s: 12_800,
        open_cmd: "cd '/projects/fast-store' && claude --resume demo-queue-benchmark",
        steps: &[
            Step(0, Working, None, Run, "Benchmarking the queue"),
            Step(36, Working, None, Think, "Comparing the numbers"),
            Step(48, Working, None, Edit, "Editing the ring buffer"),
            Step(78, Working, None, Run, "Benchmarking the queue"),
        ],
    },
    Actor {
        id: "demo-lin-2",
        name: "Protocol audit",
        project: "fast-store",
        provider: "gemini",
        model: "Gemini",
        runs: 22,
        cost_usd: 0.44,
        began_s: 6_200,
        open_cmd: "",
        steps: &[
            Step(0, Working, None, Run, "Running the fuzzer"),
            Step(22, Working, None, Web, "Looking up the frame format"),
            Step(46, Working, None, Read, "Reading the frame parser"),
            Step(
                84,
                Needs,
                Some(Why::Approval),
                Run,
                "Wants to run the fuzzer",
            ),
            Step(108, Working, None, Run, "Running the fuzzer"),
        ],
    },
    Actor {
        id: "demo-lin-3",
        name: "Nightly lint",
        project: "cli-tools",
        provider: "codex",
        model: "Codex",
        runs: 6,
        cost_usd: 0.11,
        began_s: 3_600,
        open_cmd: "",
        steps: &[
            Step(0, Working, None, Edit, "Fixing the warnings"),
            Step(16, Working, None, Run, "Running the linter"),
            Step(32, Failed, None, Run, "The linter stopped on an error"),
            Step(74, Working, None, Think, "Trying again"),
            Step(82, Working, None, Edit, "Fixing the warnings"),
        ],
    },
];

const BUILD_NODE: &[Actor] = &[
    Actor {
        id: "demo-node-1",
        name: "Release matrix",
        project: "cli-tools",
        provider: "gemini",
        model: "Gemini",
        runs: 34,
        cost_usd: 0.28,
        began_s: 8_000,
        open_cmd: "",
        steps: &[
            Step(0, Working, None, Think, "Planning the release"),
            Step(24, Working, None, Web, "Checking the target list"),
            Step(42, Working, None, Run, "Building for three systems"),
            Step(94, Working, None, Read, "Reading the build log"),
        ],
    },
    Actor {
        id: "demo-node-2",
        name: "Docs index",
        project: "docs-site",
        provider: "claude",
        model: "Sonnet",
        runs: 2,
        cost_usd: 0.05,
        began_s: 2_500,
        open_cmd: "",
        steps: &[
            Step(0, Idle, None, Other, "Nothing to do"),
            Step(62, Working, None, Web, "Fetching the page list"),
            Step(80, Working, None, Edit, "Writing the index"),
            Step(100, Idle, None, Other, "Nothing to do"),
        ],
    },
];

impl Actor {
    /// The step that runs at this second of the loop, and when the state began that it belongs to.
    /// None for the second one when the agent does the same thing all the time.
    fn at(&self, second: u64) -> (&Step, Option<u64>) {
        let now = self.steps.iter().rposition(|s| s.0 <= second).unwrap_or(0);
        let count = self.steps.len();
        // How many seconds ago it began, going back through the loop, over its start if need be.
        let mut ago = second - self.steps[now].0;
        for back in 1..count {
            let (this, before) = (
                &self.steps[(now + count + 1 - back) % count],
                &self.steps[(now + count - back) % count],
            );
            if before.1 != self.steps[now].1 {
                return (&self.steps[now], Some(ago));
            }
            ago += (this.0 + LOOP_S - before.0) % LOOP_S;
        }
        (&self.steps[now], None)
    }

    fn record(
        &self,
        index: u64,
        now_s: u64,
        second: u64,
        fixed: bool,
        show_text: bool,
    ) -> AgentRecord {
        let (step, began_ago) = self.at(second);
        // Somebody who works all the time gets a new prompt now and then, each at another moment.
        let long_turn = if fixed {
            200 + 70 * index
        } else {
            (now_s + 170 * index) % 900
        };
        let state_ago = began_ago.unwrap_or(long_turn);
        // While it works something is written every few seconds. Otherwise nothing is.
        let quiet = if step.1 == Working {
            state_ago.min(1 + (index * 3) % 7)
        } else {
            state_ago
        };
        let mut rec = AgentRecord {
            id: self.id.to_string(),
            name: self.name.to_string(),
            project: self.project.to_string(),
            provider: self.provider.to_string(),
            model: self.model.to_string(),
            state: step.1,
            why: step.2,
            activity: step.3,
            state_s: now_s.saturating_sub(state_ago),
            since_s: (now_s - now_s % 86_400).saturating_sub(self.began_s),
            updated_s: now_s.saturating_sub(quiet),
            runs: self.runs,
            cost_usd: self.cost_usd,
            source: "demo".to_string(),
            open_cmd: self.open_cmd.to_string(),
            ..AgentRecord::default()
        };
        rec.line = if show_text {
            step.4.to_string()
        } else {
            rec.plain_line().to_string()
        };
        rec
    }
}

/// Numbers that breathe a little, so the bars on the screen are not frozen.
fn machine(
    os: &str,
    arch: &str,
    cores: usize,
    cpu: (f64, f64),
    shift: f64,
    now_s: u64,
) -> MachineMetrics {
    let turn = (now_s % 60) as f64 / 60.0 * std::f64::consts::TAU;
    MachineMetrics {
        os: os.to_string(),
        arch: arch.to_string(),
        cpu_cores: cores,
        cpu_pct: Some(cpu.0 + cpu.1 * (turn + shift).sin()),
        ..MachineMetrics::default()
    }
}

pub fn apply_demo_tick(fleet: &mut FleetState, now_s: u64, profile: DemoProfile, show_text: bool) {
    let (second, fixed) = match profile {
        DemoProfile::Active => (now_s % LOOP_S, false),
        DemoProfile::Calm => (CALM_AT_S, true),
        DemoProfile::Stale => (STALE_AT_S, true),
    };
    let mut index = 0;
    let mut cast = |fleet: &FleetState, host_id: &str, actors: &[Actor]| -> Vec<AgentRecord> {
        let mut all = Vec::new();
        for actor in actors {
            index += 1;
            let mut rec = actor.record(index, now_s, second, fixed, show_text);
            // Midnight passes, but a chat that is already on the screen did not begin again.
            if let Some(known) = fleet.find_agent(host_id, actor.id) {
                rec.since_s = known.since_s;
            }
            all.push(rec);
        }
        all
    };

    let mac = MachineMetrics {
        ram_used_gb: 11.4,
        ram_total_gb: 24.0,
        temp_c: Some(58.0),
        gpu_util_pct: Some(18.0),
        gpu_temp_c: Some(54.0),
        load_1m: 2.15,
        battery_pct: Some(92),
        ..machine("macos", "aarch64", 12, (34.0, 9.0), 0.0, now_s)
    };
    let agents = cast(fleet, HUB.0, STUDIO_MAC);
    fleet.ingest_host_ok(HUB.0, HUB.1, Some(mac), agents, now_s);

    let linux = MachineMetrics {
        ram_used_gb: 18.2,
        ram_total_gb: 32.0,
        temp_c: Some(67.0),
        gpu_util_pct: Some(41.0),
        gpu_temp_c: Some(62.0),
        load_1m: 4.40,
        ..machine("linux", "x86_64", 16, (52.0, 14.0), 2.9, now_s)
    };
    let agents = cast(fleet, "dev-linux", DEV_LINUX);
    fleet.ingest_host_ok("dev-linux", "Dev Linux", Some(linux), agents, now_s);

    let node = MachineMetrics {
        ram_used_gb: 4.8,
        ram_total_gb: 16.0,
        temp_c: Some(46.0),
        load_1m: 0.65,
        ..machine("linux", "x86_64", 8, (12.0, 4.0), 2.4, now_s)
    };
    let heard_s = match profile {
        // Last heard from 50 seconds ago. Its agents stay on the screen, marked as old.
        DemoProfile::Stale => now_s.saturating_sub(50),
        _ => now_s,
    };
    let agents = cast(fleet, "build-node", BUILD_NODE);
    fleet.ingest_host_ok("build-node", "Build Node", Some(node), agents, heard_s);
    fleet.tick(now_s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::JsonVal;
    use crate::model::FleetConfig;
    use std::collections::{HashMap, HashSet};

    const START: u64 = 1_790_000_040; // The first second of a loop.

    fn agents(fleet: &FleetState, now_s: u64) -> HashMap<String, AgentRecord> {
        let hosts = [HUB.0, "dev-linux", "build-node"];
        let snap = fleet.snapshot_json(now_s, true, "test", true);
        snap.get("agents")
            .and_then(JsonVal::as_arr)
            .unwrap()
            .iter()
            .map(|a| a.get("id").and_then(JsonVal::as_str).unwrap())
            .map(|id| {
                let rec = hosts.iter().find_map(|h| fleet.find_agent(h, id)).unwrap();
                (id.to_string(), rec.clone())
            })
            .collect()
    }

    #[test]
    fn two_minutes_hold_a_question_an_end_and_a_failure_and_never_more_than_two_wait() {
        assert_eq!(START % LOOP_S, 0);
        let mut fleet = FleetState::new(FleetConfig::default());
        let mut story: HashMap<String, Vec<AgentState>> = HashMap::new();
        let mut activities: HashSet<&'static str> = HashSet::new();
        let mut since: HashMap<String, u64> = HashMap::new();
        let midnight = START - START % 86_400;
        for now_s in midnight - LOOP_S..midnight + LOOP_S {
            apply_demo_tick(&mut fleet, now_s, DemoProfile::Active, false);
            let all = agents(&fleet, now_s);
            assert_eq!(all.len(), 8);
            let waiting = all.values().filter(|a| a.state == Needs).count();
            assert!(waiting <= 2, "{waiting} wait at second {}", now_s % LOOP_S);
            for (id, a) in all {
                assert_eq!(a.line, a.plain_line());
                assert!(
                    a.since_s <= a.state_s && a.state_s <= a.updated_s && a.updated_s <= now_s,
                    "{a:?}"
                );
                assert_eq!(
                    *since.entry(id.clone()).or_insert(a.since_s),
                    a.since_s,
                    "a house moved"
                );
                activities.insert(a.activity.as_str());
                let states = story.entry(id).or_default();
                if states.last() != Some(&a.state) {
                    states.push(a.state);
                }
            }
        }
        let has = |part: &[AgentState]| {
            story
                .values()
                .any(|s| s.windows(part.len()).any(|w| w == part))
        };
        assert!(
            has(&[Working, Needs, Working]),
            "asks, is answered, goes on"
        );
        assert!(has(&[Working, Done]), "finishes");
        assert!(
            has(&[Working, Failed, Working]),
            "fails and is started again"
        );
        for word in ["edit", "read", "run", "web", "think", "talk"] {
            assert!(activities.contains(word), "nobody does {word}");
        }
    }

    #[test]
    fn the_script_repeats_and_its_clocks_are_right() {
        let mut a = FleetState::new(FleetConfig::default());
        let mut b = FleetState::new(FleetConfig::default());
        for second in 0..LOOP_S {
            apply_demo_tick(&mut a, START + second, DemoProfile::Active, true);
            apply_demo_tick(&mut b, START + LOOP_S + second, DemoProfile::Active, true);
            let (one, two) = (
                agents(&a, START + second),
                agents(&b, START + LOOP_S + second),
            );
            for (id, x) in one {
                let y = &two[&id];
                assert_eq!(
                    (x.state, x.why, x.activity, &x.line),
                    (y.state, y.why, y.activity, &y.line)
                );
            }
        }
        let at = |second: u64, id: &str| {
            let mut fleet = FleetState::new(FleetConfig::default());
            apply_demo_tick(&mut fleet, START + second, DemoProfile::Active, false);
            agents(&fleet, START + second)[id].clone()
        };
        let asked = at(60, "demo-mac-1");
        assert_eq!(
            (asked.state, asked.why, asked.state_s),
            (Needs, Some(Why::Question), START + 44)
        );
        assert_eq!(
            asked.updated_s,
            START + 44,
            "it has been quiet since it asked"
        );
        assert_eq!(at(70, "demo-mac-1").state_s, START + 68);
        // Its work began before the loop started over.
        assert_eq!(at(10, "demo-mac-1").state_s, START + 68 - LOOP_S);
        assert_eq!(at(10, "demo-node-2").state_s, START + 100 - LOOP_S);
    }

    #[test]
    fn calm_and_stale_are_always_the_same_picture() {
        for (profile, waiting) in [(DemoProfile::Calm, 0), (DemoProfile::Stale, 1)] {
            let mut pictures = HashSet::new();
            for now_s in [START, START + 7, START + 59, START + 86_400 * 3 + 101] {
                let mut fleet = FleetState::new(FleetConfig::default());
                apply_demo_tick(&mut fleet, now_s, profile, false);
                let mut all: Vec<String> = agents(&fleet, now_s)
                    .values()
                    .map(|a| {
                        format!(
                            "{} {:?} {:?} {} {}",
                            a.id,
                            a.state,
                            a.activity,
                            a.line,
                            now_s - a.state_s
                        )
                    })
                    .collect();
                all.sort();
                pictures.insert(all.join("\n"));
                let snap = fleet.snapshot_json(now_s, true, "test", true);
                let totals = snap.get("totals").unwrap();
                assert_eq!(
                    totals.get("waiting").and_then(JsonVal::as_u64),
                    Some(waiting)
                );
                let stale = u64::from(profile == DemoProfile::Stale);
                assert_eq!(
                    totals.get("hosts_stale").and_then(JsonVal::as_u64),
                    Some(stale)
                );
            }
            assert_eq!(pictures.len(), 1, "{profile:?}");
        }
    }

    #[test]
    fn two_agents_have_a_command_and_none_has_a_link() {
        let mut fleet = FleetState::new(FleetConfig::default());
        apply_demo_tick(&mut fleet, START, DemoProfile::Active, false);
        let all = agents(&fleet, START);
        assert_eq!(all.values().filter(|a| !a.open_cmd.is_empty()).count(), 2);
        assert!(all.values().all(|a| a.open_url.is_empty()));
    }
}
