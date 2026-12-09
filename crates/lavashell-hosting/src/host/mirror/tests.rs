// SPDX-License-Identifier: GPL-3.0-only
use super::{MirrorFrameError, MirroredScene};
use crate::host::GuestDetached;
use crate::host::arrival::ArrivedScene;
use crate::host::surfaces::HostedSurfaces;
use lavashell_actor::Closed;
use lavashell_core::scene::tree::{Change, Group, Node, SceneNodeId};
use lavashell_core::scene::{ChangeSink, SinkId};
use lavashell_hosting_protocol::{SceneElement, SceneRevision, UpdateBase};
use lavashell_platform::ExportedSurfaces;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Shown {
    Restart,
    Insert(SceneNodeId),
    Remove(SceneNodeId),
    Other,
    FrameEnd,
}

#[derive(Default)]
struct RecordedSink {
    id: SinkId,
    shown: Vec<Shown>,
}

impl ChangeSink for RecordedSink {
    type Error = Closed;

    fn id(&self) -> SinkId {
        self.id.clone()
    }

    fn change(&mut self, change: Change) -> Result<(), Closed> {
        self.shown.push(match change {
            Change::Insert { id, .. } => Shown::Insert(id),
            Change::Remove { id } => Shown::Remove(id),
            _ => Shown::Other,
        });
        Ok(())
    }

    fn end_frame(&mut self) -> Result<(), Closed> {
        self.shown.push(Shown::FrameEnd);
        Ok(())
    }

    fn restart(&mut self) -> Result<(), Closed> {
        self.shown.push(Shown::Restart);
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error("the guest scene does not apply")]
    Detached(#[from] GuestDetached),
    #[error("the mirrored scene cannot be framed: {0:?}")]
    Frame(MirrorFrameError),
}

fn group(id: u64) -> SceneElement {
    SceneElement::Change(Change::Insert {
        id: SceneNodeId(id),
        parent: None,
        index: 0,
        node: Node::Group(Group::default()),
    })
}

fn scene(
    revision: u64,
    base: UpdateBase<SceneRevision>,
    elements: Vec<SceneElement>,
) -> ArrivedScene {
    ArrivedScene {
        revision: SceneRevision(revision),
        base,
        elements,
    }
}

#[test]
fn a_mirrored_scene_rebuilds_in_a_new_sink_and_streams_only_later_changes_to_it()
-> Result<(), TestError> {
    let (exporter, queue) = ExportedSurfaces::channel();
    drop(queue);
    let surfaces = HostedSurfaces::new(exporter);
    let mut mirrored = MirroredScene::default();
    assert_eq!(
        mirrored.apply(
            scene(1, UpdateBase::Empty, vec![group(1), group(2)]),
            &surfaces,
        )?,
        SceneRevision(1)
    );
    let mut first = RecordedSink::default();
    mirrored.frame_into(&mut first).map_err(TestError::Frame)?;
    let mut second = RecordedSink::default();
    mirrored.frame_into(&mut second).map_err(TestError::Frame)?;
    assert!(!mirrored.needs_frame());
    let removal = SceneElement::Change(Change::Remove { id: SceneNodeId(1) });
    let update = scene(2, UpdateBase::Previous(SceneRevision(1)), vec![removal]);
    assert_eq!(mirrored.apply(update, &surfaces)?, SceneRevision(2));
    assert!(mirrored.needs_frame());
    mirrored.frame_into(&mut second).map_err(TestError::Frame)?;

    let rebuilt = [
        Shown::Restart,
        Shown::Insert(SceneNodeId(2)),
        Shown::Insert(SceneNodeId(1)),
        Shown::FrameEnd,
    ];
    assert_eq!(first.shown, rebuilt);
    assert_eq!(
        second.shown,
        [
            rebuilt.as_slice(),
            &[Shown::Remove(SceneNodeId(1)), Shown::FrameEnd]
        ]
        .concat()
    );
    Ok(())
}
