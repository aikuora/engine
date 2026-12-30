use serde_json::json;

use super::super::Method;
use super::*;

fn approval(state: ApprovalState) -> Approval {
    Approval {
        run: RunId::parse("6c1d2e3f-4a5b-4c6d-8e7f-9a0b1c2d3e4f").unwrap(),
        step: None,
        person: None,
        state,
        past: false,
        alone: false,
        answered: None,
    }
}

fn pending(count: usize) -> Vec<Approval> {
    vec![approval(ApprovalState::Pending); count]
}

/// The tree of a list of `count` writes, at version 1.
fn tree(count: usize) -> InterfaceTree {
    let effect = |n: usize| {
        json!({"kind": "effect", "id": format!("write-{n}"), "tool": "add_note",
               "connector": "notes", "host": "api.notes.example", "method": "POST",
               "path": "/notes", "write": true, "children": []})
    };
    let mut children: Vec<_> = (1..=count).map(effect).collect();
    children.push(json!({"kind": "action", "id": "approve", "action": "approve"}));
    children.push(json!({"kind": "action", "id": "reject", "action": "reject"}));
    serde_json::from_value(json!({
        "id": "5f0c7a3e-2b1d-4e8f-9a6c-3d2e1f0a9b8c",
        "version": 1,
        "root": {"kind": "list", "id": "list", "number": 1, "of": 1, "count": count,
                 "total_count": count, "children": children}
    }))
    .unwrap()
}

/// How each of three writes is left by `node`, with `out` taken out.
fn left(node: &str, out: Option<&[&str]>) -> Result<Vec<Option<NotApproved>>, Conflict> {
    let out: Option<Vec<String>> = out.map(|out| out.iter().map(ToString::to_string).collect());
    let given = Given {
        version: 1,
        node,
        taken_out: out.as_deref(),
    };
    let settled = judge_list(&pending(3), Some(&tree(3)), given)?;
    Ok(settled.into_iter().map(|each| each.ends).collect())
}

#[test]
fn an_answer_approves_what_was_not_taken_out_and_a_no_stops_all() {
    let (out, no) = (Some(NotApproved::TakenOut), Some(NotApproved::Rejected));
    assert_eq!(left("approve", Some(&[])), Ok(vec![None; 3]));
    assert_eq!(
        left("approve", Some(&["write-2"])),
        Ok(vec![None, out, None])
    );
    let all = Some(&["write-3", "write-1", "write-2"][..]);
    assert_eq!(left("approve", all), Ok(vec![no; 3]));
    assert_eq!(left("reject", None), Ok(vec![no; 3]));
    assert_eq!(left("reject", Some(&["write-1"])), Ok(vec![no; 3]));
}

/// Approvals attack 30: an answer holds only for what was seen, and says what it took out.
#[test]
fn an_answer_that_does_not_name_what_it_saw_is_refused_whole() {
    assert_eq!(left("approve", None), Err(Conflict::TakenOut));
    for out in [
        &["write-4"][..],
        &["write-1", "write-1"],
        &["approve"],
        &["list"],
        &[""],
    ] {
        assert_eq!(left("approve", Some(out)), Err(Conflict::Node), "{out:?}");
    }
    assert_eq!(left("write-1", Some(&[])), Err(Conflict::Node));
    let given = |version| Given {
        version,
        node: "approve",
        taken_out: Some(&[]),
    };
    let judged = |count, tree: Option<&InterfaceTree>, version| {
        judge_list(&pending(count), tree, given(version)).map(|settled| settled.len())
    };
    assert_eq!(judged(3, Some(&tree(3)), 2), Err(Conflict::Version));
    assert_eq!(judged(3, None, 1), Err(Conflict::Version));
    assert_eq!(judged(4, Some(&tree(3)), 1), Err(Conflict::Version));
}

#[test]
fn a_list_stands_where_its_approvals_do_and_is_answered_once() {
    use ApprovalState::{Approved, Cancelled, Expired, Pending, Rejected};
    for (states, stands, conflict) in [
        (vec![Pending, Pending], Pending, None),
        (vec![Rejected, Approved], Approved, Some(Conflict::Answered)),
        (vec![Rejected, Rejected], Rejected, Some(Conflict::Answered)),
        (vec![Expired, Expired], Expired, Some(Conflict::Expired)),
        (vec![Cancelled], Cancelled, Some(Conflict::Cancelled)),
    ] {
        let listed: Vec<_> = states.into_iter().map(approval).collect();
        assert_eq!(list_state(&listed), stands);
        let given = Given {
            version: 1,
            node: "reject",
            taken_out: None,
        };
        let judged = judge_list(&listed, Some(&tree(listed.len())), given);
        assert_eq!(judged.err(), conflict, "{stands:?}");
    }
    let mut past = pending(2);
    past[1].past = true;
    let given = Given {
        version: 1,
        node: "approve",
        taken_out: Some(&[]),
    };
    let judged = judge_list(&past, Some(&tree(2)), given);
    assert_eq!(judged, Err(Conflict::Expired));
}

#[test]
fn writes_are_shown_with_those_of_their_endpoint_and_person_in_order() {
    let person = PersonId::parse("7a1c3e5f-0000-4000-8000-000000000001").unwrap();
    let write = |n: u32, name: &str, person: Option<&PersonId>| Gathered {
        run: RunId::parse(&format!("7a1c3e5f-0000-4000-8000-0000000001{n:02}")).unwrap(),
        approval: ApprovalId::parse(&format!("7a1c3e5f-0000-4000-8000-0000000002{n:02}")).unwrap(),
        person: person.cloned(),
        tool: ToolName::parse("add_note").unwrap(),
        endpoint: Endpoint {
            connector: "notes".to_owned(),
            name: name.to_owned(),
            method: Method::Post,
            path: "/notes".to_owned(),
        },
        facts: String::new(),
    };
    let writes = [
        write(1, "create", Some(&person)),
        write(2, "delete", Some(&person)),
        write(3, "create", Some(&person)),
        write(4, "create", None),
    ];
    let [first, second, third, fourth] = writes.clone();
    assert_eq!(
        alike(writes.to_vec()),
        [vec![first, third], vec![second], vec![fourth]]
    );
}
