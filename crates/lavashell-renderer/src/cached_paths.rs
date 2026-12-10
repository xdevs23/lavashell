// SPDX-License-Identifier: GPL-3.0-only
use crate::bridge::point;
use lavashell_core::prelude::Point;
use lavashell_core::scene::{PathSegments, Segment};
use lavashell_draw::{DrawError, PathCommand, PathContour, PathData};
use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::{Arc, Weak};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PathCacheKey {
    start_x: u64,
    start_y: u64,
    segments: usize,
    len: usize,
    closed: bool,
}

impl PathCacheKey {
    fn new(start: Point, segments: &[Segment], closed: bool) -> Self {
        Self {
            start_x: (start.x.get() + 0.0).to_bits(),
            start_y: (start.y.get() + 0.0).to_bits(),
            segments: segments.as_ptr().addr(),
            len: segments.len(),
            closed,
        }
    }
}

struct CachedSharedPath {
    liveness: Weak<[Segment]>,
    data: Arc<PathData>,
}

#[derive(Default)]
struct CacheState {
    static_paths: HashMap<PathCacheKey, Weak<PathData>>,
    shared_paths: HashMap<PathCacheKey, CachedSharedPath>,
}

#[derive(Default)]
pub(crate) struct CachedPaths(RefCell<CacheState>);

impl CachedPaths {
    pub fn path_data(
        &self,
        start: Point,
        segments: &PathSegments,
        closed: bool,
    ) -> Result<Arc<PathData>, DrawError> {
        let mut state = self.0.borrow_mut();
        match segments {
            PathSegments::Static(slice) => {
                let key = PathCacheKey::new(start, slice, closed);
                if let Some(cached) = state.static_paths.get(&key).and_then(Weak::upgrade) {
                    return Ok(cached);
                }
                let data = Arc::new(build_path_data(start, slice, closed)?);
                state.static_paths.extend([(key, Arc::downgrade(&data))]);
                Ok(data)
            }
            PathSegments::Shared(arc) => {
                let key = PathCacheKey::new(start, arc, closed);
                match state.shared_paths.entry(key) {
                    Entry::Occupied(entry) => Ok(Arc::clone(&entry.get().data)),
                    Entry::Vacant(entry) => {
                        let data = Arc::new(build_path_data(start, arc, closed)?);
                        let inserted = entry.insert(CachedSharedPath {
                            liveness: Arc::downgrade(arc),
                            data,
                        });
                        Ok(Arc::clone(&inserted.data))
                    }
                }
            }
        }
    }

    pub fn forget_dropped(&mut self) {
        let state = self.0.get_mut();
        state
            .static_paths
            .retain(|_, cached| cached.strong_count() > 0);
        state
            .shared_paths
            .retain(|_, cached| cached.liveness.strong_count() > 0);
    }
}

fn build_path_data(
    start: Point,
    segments: &[Segment],
    closed: bool,
) -> Result<PathData, DrawError> {
    let mut commands = Vec::with_capacity(segments.len() + 1 + usize::from(closed));
    commands.push(PathCommand::MoveTo(point(start)?));
    for segment in segments {
        commands.push(match *segment {
            Segment::Line(to) => PathCommand::LineTo(point(to)?),
            Segment::Quadratic { control, to } => PathCommand::QuadTo(point(control)?, point(to)?),
            Segment::Cubic {
                first_control,
                second_control,
                to,
            } => PathCommand::CubicTo(point(first_control)?, point(second_control)?, point(to)?),
        });
    }
    if closed {
        commands.push(PathCommand::Close);
    }
    Ok(PathData::from_contours(vec![PathContour::new(commands)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_error::TestError;
    use lavashell_core::prelude::{Dp, DpExt};

    const STATIC_SEGMENTS: &[Segment] = &[
        Segment::Line(Point::new(Dp::new(10.0), Dp::ZERO)),
        Segment::Line(Point::new(Dp::new(5.0), Dp::new(10.0))),
    ];

    #[test]
    fn static_segments_reuse_retained_arc_across_forget_and_evict_when_dropped()
    -> Result<(), TestError> {
        let mut cache = CachedPaths::default();
        let start = Point::new(0.dp(), 0.dp());
        let segments = PathSegments::Static(STATIC_SEGMENTS);
        let first = cache.path_data(start, &segments, true)?;
        cache.forget_dropped();
        let second = cache.path_data(start, &segments, true)?;
        assert!(Arc::ptr_eq(&first, &second));

        let open = cache.path_data(start, &segments, false)?;
        assert!(!Arc::ptr_eq(&first, &open));
        assert_eq!(cache.0.borrow().static_paths.len(), 2);

        drop(open);
        cache.forget_dropped();
        assert_eq!(cache.0.borrow().static_paths.len(), 1);

        drop(first);
        drop(second);
        cache.forget_dropped();
        assert!(cache.0.borrow().static_paths.is_empty());
        Ok(())
    }

    #[test]
    fn shared_segments_reuse_the_same_arc_until_dropped_and_forgotten() -> Result<(), TestError> {
        let mut cache = CachedPaths::default();
        let start = Point::new(1.dp(), 2.dp());
        let shared = PathSegments::Shared(Arc::from(STATIC_SEGMENTS));
        let first = cache.path_data(start, &shared, true)?;
        let second = cache.path_data(start, &shared.clone(), true)?;
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(cache.0.borrow().shared_paths.len(), 1);

        drop(shared);
        cache.forget_dropped();
        assert!(cache.0.borrow().shared_paths.is_empty());
        Ok(())
    }
}
