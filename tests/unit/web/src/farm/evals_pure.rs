//! How an agent is measured, pure: the Agents list's badge, the agent page's
//! Evals section, and which hard failure the dashboard would show.

use systemprompt_web_admin_agent_farm::agent_evals_section::evals_section;
use systemprompt_web_admin_agent_farm::agents_evals::{
    evals_badge, hard_failure_of, platform_badge, unavailable_badge,
};
use systemprompt_web_admin_agent_farm::models_evals::{
    AgentEvals, EvalCriterionState, EvalHealthItem, EvalLastFailure, EvalsCriterionPlain,
    EvalsPlain, EvalsReviewer, EvalsState,
};

fn hard(id: &str, n: i64, failures: i64, failure: Option<EvalLastFailure>) -> EvalCriterionState {
    EvalCriterionState {
        criterion: id.to_owned(),
        question: format!("question for {id}"),
        hard: true,
        n,
        failures: Some(failures),
        meets: (n > 0).then_some(failures == 0),
        last_failure: failure,
        ..EvalCriterionState::default()
    }
}

fn soft(id: &str, n: i64, accuracy: f64, ci: [f64; 2], threshold: f64, meets: bool) -> EvalCriterionState {
    EvalCriterionState {
        criterion: id.to_owned(),
        question: format!("question for {id}"),
        hard: false,
        n,
        accuracy: Some(accuracy),
        ci: Some(ci.to_vec()),
        threshold: Some(threshold),
        meets: Some(meets),
        ..EvalCriterionState::default()
    }
}

fn plain_criterion(id: &str, threshold: Option<f64>) -> EvalsCriterionPlain {
    EvalsCriterionPlain {
        criterion: id.to_owned(),
        question: format!("question for {id}"),
        answered_by: "code".to_owned(),
        from: "yours".to_owned(),
        threshold,
    }
}

fn enabled(criteria: Vec<EvalCriterionState>, health: Vec<EvalHealthItem>) -> AgentEvals {
    AgentEvals {
        enabled: true,
        plain: EvalsPlain {
            summary: Some("1 criteria that can never fail and 1 that is measured".to_owned()),
            ..EvalsPlain::default()
        },
        state: EvalsState {
            window_days: 30,
            runs: 40,
            criteria,
            health,
        },
        reviewer: EvalsReviewer::default(),
    }
}

#[test]
fn a_disabled_agent_shows_off_with_the_farms_own_sentence() {
    let evals = AgentEvals {
        enabled: false,
        plain: EvalsPlain {
            summary: Some("Sin evals a propósito: too new".to_owned()),
            ..EvalsPlain::default()
        },
        ..AgentEvals::default()
    };
    let badge = evals_badge(&evals);
    assert_eq!(badge.tone, "muted");
    assert_eq!(badge.text, "off");
    assert_eq!(badge.note.as_deref(), Some("Sin evals a propósito: too new"));
    assert_eq!(platform_badge().text, "not tracked");
    assert_eq!(unavailable_badge().text, "—");
}

#[test]
fn a_hard_failure_outranks_everything_else_and_picks_the_most_recent() {
    let older = EvalLastFailure {
        id: Some("t1".to_owned()),
        at: Some("2026-12-01T00:00:00Z".to_owned()),
        reason: Some("older".to_owned()),
    };
    let newer = EvalLastFailure {
        id: Some("t2".to_owned()),
        at: Some("2026-12-15T00:00:00Z".to_owned()),
        reason: Some("field close_reason = not_planned".to_owned()),
    };
    let evals = enabled(
        vec![
            hard("a", 10, 1, Some(older)),
            hard("b", 10, 1, Some(newer)),
        ],
        vec![],
    );
    let failure = hard_failure_of(&evals).expect("a hard failure");
    assert_eq!(failure.reason, Some("field close_reason = not_planned"));
    assert_eq!(failure.task_id, Some("t2"));
    let badge = evals_badge(&evals);
    assert_eq!(badge.tone, "err");
    assert_eq!(badge.text, "failing");
}

#[test]
fn below_target_and_a_tuning_issue_are_both_warnings_hard_failure_wins() {
    let below = enabled(vec![soft("x", 20, 0.5, [0.3, 0.7], 0.9, false)], vec![]);
    assert_eq!(evals_badge(&below).text, "1 below target");

    let tuning = enabled(
        vec![soft("x", 20, 0.95, [0.8, 0.99], 0.9, true)],
        vec![EvalHealthItem {
            kind: "saturated".to_owned(),
            criterion: Some("x".to_owned()),
            says: "nothing left to win here".to_owned(),
        }],
    );
    let badge = evals_badge(&tuning);
    assert_eq!(badge.tone, "warn");
    assert_eq!(badge.text, "needs tuning");

    let clean = enabled(
        vec![soft("x", 20, 0.95, [0.8, 0.99], 0.9, true)],
        vec![EvalHealthItem {
            kind: "noise".to_owned(),
            criterion: None,
            says: "an improvement smaller than this is chance".to_owned(),
        }],
    );
    assert_eq!(evals_badge(&clean).text, "on track");
}

#[test]
fn the_section_merges_plain_wording_with_the_numbers_and_drops_noise() {
    let failure = EvalLastFailure {
        id: Some("t9".to_owned()),
        at: Some("2026-12-16T09:00:00Z".to_owned()),
        reason: Some("field close_reason = not_planned".to_owned()),
    };
    let evals = AgentEvals {
        enabled: true,
        plain: EvalsPlain {
            summary: Some("1 criteria that can never fail and 1 that is measured".to_owned()),
            hard: vec![plain_criterion("never-closes", None)],
            good: vec![plain_criterion("helpful", Some(0.9))],
            ..EvalsPlain::default()
        },
        state: EvalsState {
            window_days: 30,
            runs: 40,
            criteria: vec![
                hard("never-closes", 12, 1, Some(failure)),
                soft("helpful", 22, 0.9545, [0.79, 0.98], 0.9, true),
            ],
            health: vec![
                EvalHealthItem {
                    kind: "noise".to_owned(),
                    criterion: None,
                    says: "ignored".to_owned(),
                },
                EvalHealthItem {
                    kind: "thin".to_owned(),
                    criterion: Some("helpful".to_owned()),
                    says: "22 run(s): one flaky run moves this number".to_owned(),
                },
            ],
        },
        reviewer: EvalsReviewer {
            enabled: true,
            agent: Some("my-helper-reviewer".to_owned()),
            schedules: vec!["sch_1".to_owned()],
        },
    };
    let section = evals_section(&evals);
    assert_eq!(section.hard.len(), 1);
    assert_eq!(section.hard[0].tone, "err");
    assert_eq!(section.hard[0].stat, "1 failure(s) in 12 runs");
    assert_eq!(
        section.hard[0].last_failure.as_deref(),
        Some("field close_reason = not_planned · 2026-12-16 09:00:00 UTC")
    );
    assert_eq!(section.good.len(), 1);
    assert_eq!(section.good[0].tone, "ok");
    assert_eq!(section.good[0].stat, "95% (79–98%) over 22 · target 90%");
    assert_eq!(section.health.len(), 1, "{:?}", section.health);
    assert_eq!(
        section.reviewer.as_deref(),
        Some("Has its own reviewer, my-helper-reviewer, 1 schedule")
    );
}
