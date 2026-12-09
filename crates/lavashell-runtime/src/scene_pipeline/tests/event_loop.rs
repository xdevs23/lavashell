// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_event_loop::{SteppedEventLoop, WakeOrder};
use lavashell_actor::{EventLoop, SteppedClock};
use lavashell_core::scene::tree::{Group, Node};
use std::rc::Rc;

fn start_on_event_loop() -> Result<
    (
        Rc<SteppedEventLoop>,
        ScenePipeline,
        mpsc::Receiver<BuilderReport>,
    ),
    Error,
> {
    let clock = SteppedClock::starting_at(Duration::ZERO);
    let event_loop = Rc::new(SteppedEventLoop::new(
        clock.clone(),
        WakeOrder::FirstWokenFirst,
    ));
    let (reports, received) = mpsc::channel();
    let observer = move |report: BuilderReport| reports.send(report).map_err(|_unsent| Closed);
    let home = ActorHome::EventLoop(Rc::clone(&event_loop) as Rc<dyn EventLoop>);
    let pipeline = ScenePipeline::start(&home, Box::new(observer), &clock)?;
    event_loop.run_until_idle();
    Ok((event_loop, pipeline, received))
}

fn built_sequences(reports: &mpsc::Receiver<BuilderReport>) -> Vec<Option<FrameSequence>> {
    (reports.try_iter())
        .filter_map(|report| match report {
            BuilderReport::Built { sequence, .. } => Some(sequence),
            BuilderReport::StateChanged { .. } | BuilderReport::Restart { .. } => None,
        })
        .collect()
}

fn insert_group(
    pipeline: &mut ScenePipeline,
    id: u64,
    parent: Option<u64>,
    sequence: u64,
) -> TestResult {
    let mut sink = pipeline.sink(surface()?, Some(FrameSequence(sequence)));
    sink.change(Change::Insert {
        id: SceneNodeId(id),
        parent: parent.map(SceneNodeId),
        index: 0,
        node: Node::Group(Group::default()),
    })?;
    Ok(sink.end_frame()?)
}

#[test]
fn an_end_a_restart_and_a_retire_offered_to_a_closed_intake_wait_on_the_event_loop_until_the_builder_asks()
-> TestResult {
    let (event_loop, mut pipeline, reports) = start_on_event_loop()?;
    insert_group(&mut pipeline, 1, None, 1)?;
    event_loop.run_until_idle();
    assert_eq!(built_sequences(&reports), [Some(FrameSequence(1))]);
    pipeline
        .sink(surface()?, Some(FrameSequence(2)))
        .end_frame()?;
    insert_group(&mut pipeline, 2, Some(1), 3)?;
    insert_group(&mut pipeline, 3, Some(1), 4)?;
    assert_eq!(event_loop.take_woken_turn(), Some(()));
    assert_eq!(event_loop.woken_turns(), 1);
    pipeline
        .sink(surface()?, Some(FrameSequence(5)))
        .end_frame()?;
    pipeline.sink(surface()?, None).restart()?;
    pipeline.retire(surface()?)?;
    assert_eq!(event_loop.woken_turns(), 1);
    assert_eq!(built_sequences(&reports), []);
    assert!(!pipeline.built(surface()?).scene.is_empty());
    event_loop.run_until_idle();
    assert_eq!(
        built_sequences(&reports),
        [Some(FrameSequence(2)), Some(FrameSequence(4))]
    );
    assert!(pipeline.built(surface()?).scene.is_empty());
    assert!(pipeline.end().is_none());
    Ok(())
}

#[test]
fn a_pipeline_whose_choreographer_ended_keeps_running_until_its_builder_ended_too() -> TestResult {
    let (event_loop, mut pipeline, reports) = start_on_event_loop()?;
    pipeline.request_stop();
    assert_eq!(event_loop.take_woken_turn(), Some(()));
    assert_eq!(event_loop.turns_left(), 1);
    assert!(pipeline.end().is_none());
    event_loop.run_until_idle();
    assert_eq!(event_loop.turns_left(), 0);
    assert!(matches!(pipeline.end(), Some(Ok(()))));
    assert_eq!(built_sequences(&reports), []);
    Ok(())
}

#[test]
fn a_pipeline_dropped_on_the_event_loop_stops_both_actors() -> TestResult {
    let (event_loop, mut pipeline, reports) = start_on_event_loop()?;
    insert_group(&mut pipeline, 1, None, 1)?;
    drop(pipeline);
    event_loop.run_until_idle();
    assert_eq!(event_loop.turns_left(), 0);
    assert_eq!(built_sequences(&reports), [Some(FrameSequence(1))]);
    Ok(())
}
