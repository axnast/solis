//! Editing operations on the timeline: professional NLE behaviours implemented as
//! pure functions over the project model, so every one of them is testable without
//! a window.
//!
//! The vocabulary follows the standard NLE set:
//!
//! * **trim** — change one edge of a clip, leaving a gap.
//! * **ripple trim** — change one edge and shift everything after it, closing/opening
//!   the gap so the sequence stays contiguous.
//! * **roll** — move the cut point between two adjacent clips, changing both durations
//!   while keeping the sequence length fixed.
//! * **slip** — move a clip's source window without moving the clip on the timeline.
//! * **slide** — move a clip, adjusting its neighbours' edges to fill the space.
//! * **insert** — drop a clip at the playhead, pushing everything right.
//! * **overwrite** — drop a clip at the playhead, replacing what is under it.
//! * **lift** — delete a clip and leave a gap.
//! * **ripple delete** — delete a clip and close the gap.

use solis_media::timeline::{Clip, MediaRef, Project, TrackKind};

/// Smallest clip the editor will produce, in seconds.
pub const MIN_CLIP: f64 = 1.0 / 120.0;

/// Which edge of a clip a trim applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    In,
    Out,
}

/// Result of an edit that the caller may want to report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditResult {
    Applied,
    /// The edit would have produced an invalid clip (zero/negative duration, or it
    /// would have run past the end of the source).
    Rejected,
    /// No clip with that id on that track.
    NotFound,
}

impl EditResult {
    pub fn applied(&self) -> bool {
        matches!(self, EditResult::Applied)
    }
}

fn locate(project: &Project, track_id: u64, clip_id: u64) -> Option<(usize, usize)> {
    let ti = project.tracks.iter().position(|t| t.id == track_id)?;
    let ci = project.tracks[ti].clips.iter().position(|c| c.id == clip_id)?;
    Some((ti, ci))
}

/// Length of the source media, when known. `None` means "unbounded" (a solid, or a
/// file the editor has no probe for), in which case trimming-out is only limited by
/// the timeline.
pub fn source_duration(media: &MediaRef, probe: &dyn Fn(&str) -> Option<f64>) -> Option<f64> {
    match media {
        MediaRef::File { path, .. } => probe(path),
        _ => None,
    }
}

/// Trim one edge of a clip without moving its neighbour (leaves/creates a gap).
///
/// `delta` is in timeline seconds and is signed: positive extends the clip.
pub fn trim(
    project: &mut Project,
    track_id: u64,
    clip_id: u64,
    edge: Edge,
    delta: f64,
    source_len: Option<f64>,
) -> EditResult {
    let Some((ti, ci)) = locate(project, track_id, clip_id) else {
        return EditResult::NotFound;
    };
    let clip = &project.tracks[ti].clips[ci];
    let (start, dur, src_in, speed) = (clip.start, clip.duration, clip.source_in, clip.speed.max(1e-6));

    let (new_start, new_dur, new_in) = match edge {
        Edge::In => {
            // Moving the in point left extends the clip and consumes earlier source.
            let d = delta.min(dur - MIN_CLIP);
            let mut new_in = src_in - d * speed;
            let mut d = d;
            if source_len.is_some() && new_in < 0.0 {
                // Cannot reveal source before 0: clamp.
                let usable = src_in / speed;
                d = d.min(usable);
                new_in = src_in - d * speed;
            }
            (start + d, dur - d, new_in.max(0.0))
        }
        Edge::Out => {
            let mut d = delta;
            if source_len.is_some() {
                let remaining = source_len.unwrap_or(0.0) - (src_in + dur * speed);
                d = d.min(remaining / speed);
            }
            d = d.max(MIN_CLIP - dur);
            (start, dur + d, src_in)
        }
    };
    if new_dur < MIN_CLIP || new_start < -1e-9 {
        return EditResult::Rejected;
    }
    let clip = &mut project.tracks[ti].clips[ci];
    clip.start = new_start.max(0.0);
    clip.duration = new_dur;
    clip.source_in = new_in;
    project.recompute_duration();
    EditResult::Applied
}

/// Ripple trim: trim one edge and shift every later clip on the track by the same
/// amount, so the sequence stays contiguous.
pub fn ripple_trim(
    project: &mut Project,
    track_id: u64,
    clip_id: u64,
    edge: Edge,
    delta: f64,
    source_len: Option<f64>,
) -> EditResult {
    let Some((ti, ci)) = locate(project, track_id, clip_id) else {
        return EditResult::NotFound;
    };
    let old_end = project.tracks[ti].clips[ci].end();
    let r = trim(project, track_id, clip_id, edge, delta, source_len);
    if !r.applied() {
        return r;
    }
    let new_end = project.tracks[ti].clips[ci].end();
    let shift = new_end - old_end;
    if shift.abs() > 1e-12 {
        for c in project.tracks[ti].clips.iter_mut().skip(ci + 1) {
            if c.start >= old_end - 1e-9 {
                c.start = (c.start + shift).max(0.0);
            }
        }
    }
    project.recompute_duration();
    EditResult::Applied
}

/// Roll the cut between a clip and the next clip on the same track. The sequence
/// length does not change: the first clip gets longer and the second shorter (or
/// vice versa) by the same amount.
pub fn roll(
    project: &mut Project,
    track_id: u64,
    clip_id: u64,
    delta: f64,
    source_len_a: Option<f64>,
    source_len_b: Option<f64>,
) -> EditResult {
    let Some((ti, ci)) = locate(project, track_id, clip_id) else {
        return EditResult::NotFound;
    };
    let (a_start, a_dur, a_in, a_speed) = {
        let c = &project.tracks[ti].clips[ci];
        (c.start, c.duration, c.source_in, c.speed.max(1e-6))
    };
    let Some(next) = project.tracks[ti]
        .clips
        .iter()
        .filter(|c| c.start >= a_start + a_dur - 1e-9)
        .min_by(|x, y| x.start.partial_cmp(&y.start).unwrap_or(std::cmp::Ordering::Equal))
        .cloned()
    else {
        return EditResult::Rejected;
    };
    // The cut point can move at most until either clip hits MIN_CLIP.
    let max_forward = (a_dur - MIN_CLIP).min(next.duration - MIN_CLIP);
    let max_back = (next.duration - MIN_CLIP).min(a_dur - MIN_CLIP);
    let d = delta.clamp(-max_back, max_forward);
    // Out point of A and in point of B both move by `d`.
    if d.abs() < 1e-12 {
        return EditResult::Applied;
    }
    // Check source limits.
    if let Some(len) = source_len_a {
        if a_in + (a_dur + d) * a_speed > len + 1e-9 {
            return EditResult::Rejected;
        }
    }
    let b_speed = next.speed.max(1e-6);
    let new_b_in = next.source_in + d * b_speed;
    if new_b_in < -1e-9 {
        return EditResult::Rejected;
    }
    if let Some(len) = source_len_b {
        if new_b_in + (next.duration - d) * b_speed > len + 1e-9 {
            return EditResult::Rejected;
        }
    }
    project.tracks[ti].clips[ci].duration = a_dur + d;
    if let Some(bi) = project.tracks[ti].clips.iter().position(|c| c.id == next.id) {
        let b = &mut project.tracks[ti].clips[bi];
        b.start += d;
        b.duration -= d;
        b.source_in = new_b_in;
    }
    project.recompute_duration();
    EditResult::Applied
}

/// Slip: shift the source window of a clip while the clip stays put.
pub fn slip(
    project: &mut Project,
    track_id: u64,
    clip_id: u64,
    delta_source: f64,
    source_len: Option<f64>,
) -> EditResult {
    let Some((ti, ci)) = locate(project, track_id, clip_id) else {
        return EditResult::NotFound;
    };
    let c = &project.tracks[ti].clips[ci];
    let speed = c.speed.max(1e-6);
    let mut new_in = c.source_in + delta_source * speed;
    if new_in < 0.0 {
        new_in = 0.0;
    }
    if let Some(len) = source_len {
        let max_in = (len - c.duration * speed).max(0.0);
        new_in = new_in.min(max_in);
    }
    project.tracks[ti].clips[ci].source_in = new_in;
    EditResult::Applied
}

/// Slide: move a clip along the timeline, stretching/shrinking its neighbours so no
/// gap is created and the overall sequence length is unchanged.
pub fn slide(project: &mut Project, track_id: u64, clip_id: u64, delta: f64) -> EditResult {
    let Some((ti, ci)) = locate(project, track_id, clip_id) else {
        return EditResult::NotFound;
    };
    let (start, dur) = {
        let c = &project.tracks[ti].clips[ci];
        (c.start, c.duration)
    };
    let prev = project.tracks[ti]
        .clips
        .iter()
        .filter(|c| c.end() <= start + 1e-9)
        .max_by(|x, y| x.end().partial_cmp(&y.end()).unwrap_or(std::cmp::Ordering::Equal))
        .map(|c| c.id);
    let next = project.tracks[ti]
        .clips
        .iter()
        .filter(|c| c.start >= start + dur - 1e-9)
        .min_by(|x, y| x.start.partial_cmp(&y.start).unwrap_or(std::cmp::Ordering::Equal))
        .map(|c| c.id);

    // Bound the slide so neighbours never go below MIN_CLIP.
    let mut d = delta;
    if let Some(pid) = prev {
        let pd = project.tracks[ti]
            .clips
            .iter()
            .find(|c| c.id == pid)
            .map(|c| c.duration)
            .unwrap_or(0.0);
        d = d.max(MIN_CLIP - pd);
    } else {
        d = d.max(-start);
    }
    if let Some(nid) = next {
        let nd = project.tracks[ti]
            .clips
            .iter()
            .find(|c| c.id == nid)
            .map(|c| c.duration)
            .unwrap_or(0.0);
        d = d.min(nd - MIN_CLIP);
    }
    if d.abs() < 1e-12 {
        return EditResult::Rejected;
    }
    if let Some(pid) = prev {
        if let Some(p) = project.tracks[ti].clips.iter_mut().find(|c| c.id == pid) {
            p.duration += d;
        }
    }
    if let Some(nid) = next {
        if let Some(n) = project.tracks[ti].clips.iter_mut().find(|c| c.id == nid) {
            n.start += d;
            n.duration -= d;
        }
    }
    if let Some(c) = project.tracks[ti].clips.iter_mut().find(|c| c.id == clip_id) {
        c.start += d;
    }
    project.recompute_duration();
    EditResult::Applied
}

/// Lift: remove a clip, leaving a gap.
pub fn lift(project: &mut Project, track_id: u64, clip_id: u64) -> EditResult {
    let Some((ti, ci)) = locate(project, track_id, clip_id) else {
        return EditResult::NotFound;
    };
    project.tracks[ti].clips.remove(ci);
    project.recompute_duration();
    EditResult::Applied
}

/// Insert a clip at `at`, pushing later clips right by its duration.
/// Existing clips are split if the insertion point falls inside them.
pub fn insert(project: &mut Project, track_id: u64, mut clip: Clip, at: f64) -> u64 {
    let new_id = clip.id;
    let Some(ti) = project.tracks.iter().position(|t| t.id == track_id) else {
        return new_id;
    };
    let dur = clip.duration;
    // Split anything straddling the insertion point first.
    let straddling: Vec<u64> = project.tracks[ti]
        .clips
        .iter()
        .filter(|c| c.start < at - 1e-9 && c.end() > at + 1e-9)
        .map(|c| c.id)
        .collect();
    for cid in straddling {
        project.split_clip(track_id, cid, at);
    }
    // Push everything starting at or after the insertion point.
    for c in project.tracks[ti].clips.iter_mut() {
        if c.start >= at - 1e-9 {
            c.start += dur;
        }
    }
    clip.start = at;
    project.tracks[ti].clips.push(clip);
    sort_track(project, ti);
    project.recompute_duration();
    new_id
}

/// Overwrite: place a clip at `at`, replacing whatever it covers.
pub fn overwrite(project: &mut Project, track_id: u64, mut clip: Clip, at: f64) -> u64 {
    let new_id = clip.id;
    let Some(ti) = project.tracks.iter().position(|t| t.id == track_id) else {
        return new_id;
    };
    let end = at + clip.duration;
    // Trim/split existing clips out of the way.
    let victims: Vec<u64> = project.tracks[ti]
        .clips
        .iter()
        .filter(|c| c.start < end - 1e-9 && c.end() > at + 1e-9)
        .map(|c| c.id)
        .collect();
    for cid in victims {
        // Clip entirely covered: remove.
        let (cs, ce) = {
            let c = project.tracks[ti].clips.iter().find(|c| c.id == cid).unwrap();
            (c.start, c.end())
        };
        if cs >= at - 1e-9 && ce <= end + 1e-9 {
            project.tracks[ti].clips.retain(|c| c.id != cid);
        } else if cs < at - 1e-9 {
            // Extends past the start: split at `at`, keep the left part.
            project.split_clip(track_id, cid, at);
            // After splitting, the right part starts exactly at `at`.
            let right = project.tracks[ti]
                .clips
                .iter()
                .find(|c| (c.start - at).abs() < 1e-9)
                .map(|c| c.id);
            if let Some(rid) = right {
                if end < ce - 1e-9 {
                    // The right part also extends past the overwrite: split it at `end`.
                    project.split_clip(track_id, rid, end);
                    project.tracks[ti]
                        .clips
                        .retain(|c| !((c.start - at).abs() < 1e-9 && c.end() <= end + 1e-9));
                } else {
                    project.tracks[ti].clips.retain(|c| c.id != rid);
                }
            }
        } else {
            // Starts inside the overwrite and extends past `end`: trim its in point.
            let new_in_shift = end - cs;
            if let Some(c) = project.tracks[ti].clips.iter_mut().find(|c| c.id == cid) {
                c.source_in += new_in_shift * c.speed;
                c.start = end;
                c.duration = ce - end;
            }
        }
    }
    clip.start = at;
    project.tracks[ti].clips.push(clip);
    sort_track(project, ti);
    project.recompute_duration();
    new_id
}

/// Append a clip at the end of a track (used by import).
pub fn append(project: &mut Project, track_id: u64, mut clip: Clip) -> u64 {
    let new_id = clip.id;
    let Some(ti) = project.tracks.iter().position(|t| t.id == track_id) else {
        return new_id;
    };
    let end = project.tracks[ti].end();
    clip.start = end;
    project.tracks[ti].clips.push(clip);
    sort_track(project, ti);
    project.recompute_duration();
    new_id
}

fn sort_track(project: &mut Project, ti: usize) {
    project.tracks[ti]
        .clips
        .sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
}

/// Default track for a media kind.
pub fn track_kind_for(media: &MediaRef) -> TrackKind {
    match crate::project::media_kind(media) {
        crate::project::MediaKind::Audio => TrackKind::Audio,
        _ => TrackKind::Video,
    }
}

/// Ensure a track of `kind` exists, returning its id.
pub fn ensure_track(project: &mut Project, kind: TrackKind) -> u64 {
    if let Some(t) = project.tracks.iter().find(|t| t.kind == kind) {
        return t.id;
    }
    let n = project.tracks.iter().filter(|t| t.kind == kind).count() + 1;
    let name = match kind {
        TrackKind::Video => format!("V{n}"),
        TrackKind::Audio => format!("A{n}"),
        TrackKind::Title => format!("T{n}"),
        TrackKind::Adjustment => format!("ADJ{n}"),
    };
    let idx = project.add_track(kind, &name);
    project.tracks[idx].id
}

/// Clips on `track_id` that intersect `[a, b)`.
pub fn clips_in_range(project: &Project, track_id: u64, a: f64, b: f64) -> Vec<u64> {
    project
        .track(track_id)
        .map(|t| {
            t.clips
                .iter()
                .filter(|c| c.start < b - 1e-9 && c.end() > a + 1e-9)
                .map(|c| c.id)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use solis_media::timeline::MediaRef;

    fn proj_with(clips: &[(f64, f64)]) -> (Project, u64, Vec<u64>) {
        let mut p = Project::new("t", 64, 64, 30.0);
        let ti = p.add_track(TrackKind::Video, "V1");
        let tid = p.tracks[ti].id;
        let mut ids = Vec::new();
        for (i, (start, dur)) in clips.iter().enumerate() {
            let id = p.alloc_id();
            let mut c = Clip::new(id, format!("c{i}"), MediaRef::file("a.mp4"), *start, *dur);
            c.source_in = *start;
            p.tracks[ti].clips.push(c);
            ids.push(id);
        }
        p.recompute_duration();
        (p, tid, ids)
    }

    fn durs(p: &Project, tid: u64) -> Vec<(f64, f64)> {
        p.track(tid)
            .unwrap()
            .clips
            .iter()
            .map(|c| (c.start, c.duration))
            .collect()
    }

    #[test]
    fn trim_out_shortens() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 5.0)]);
        assert!(trim(&mut p, tid, ids[0], Edge::Out, -2.0, None).applied());
        assert_eq!(durs(&p, tid)[0], (0.0, 3.0));
    }

    #[test]
    fn trim_out_cannot_go_below_minimum() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 1.0)]);
        assert!(!trim(&mut p, tid, ids[0], Edge::Out, -5.0, None).applied());
        assert_eq!(durs(&p, tid)[0], (0.0, 1.0));
    }

    #[test]
    fn trim_in_moves_start_and_source() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 5.0)]);
        assert!(trim(&mut p, tid, ids[0], Edge::In, 2.0, None).applied());
        let c = &p.track(tid).unwrap().clips[0];
        assert_eq!((c.start, c.duration), (2.0, 3.0));
        assert!((c.source_in - 2.0).abs() < 1e-9);
    }

    #[test]
    fn trim_in_cannot_reveal_before_source_zero() {
        let (mut p, tid, ids) = proj_with(&[(1.0, 3.0)]);
        // source_in is 1.0, so only 1 second of earlier source exists.
        let r = trim(&mut p, tid, ids[0], Edge::In, -5.0, Some(10.0));
        assert!(r.applied());
        let c = &p.track(tid).unwrap().clips[0];
        assert!(c.source_in >= -1e-9);
        assert!((c.start - 0.0).abs() < 1e-9);
    }

    #[test]
    fn trim_out_respects_source_length() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 5.0)]);
        // Source is 6s and source_in is 0, so at most 1 extra second is available.
        assert!(trim(&mut p, tid, ids[0], Edge::Out, 10.0, Some(6.0)).applied());
        assert!((durs(&p, tid)[0].1 - 6.0).abs() < 1e-9);
    }

    #[test]
    fn ripple_trim_shifts_following_clips() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 3.0), (3.0, 3.0), (6.0, 3.0)]);
        assert!(ripple_trim(&mut p, tid, ids[0], Edge::Out, 1.0, None).applied());
        let d = durs(&p, tid);
        assert_eq!(d[0], (0.0, 4.0));
        assert_eq!(d[1].0, 4.0);
        assert_eq!(d[2].0, 7.0);
    }

    #[test]
    fn ripple_trim_negative_closes_gap() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 3.0), (3.0, 3.0)]);
        assert!(ripple_trim(&mut p, tid, ids[0], Edge::Out, -1.0, None).applied());
        let d = durs(&p, tid);
        assert_eq!(d[0], (0.0, 2.0));
        assert_eq!(d[1].0, 2.0);
    }

    #[test]
    fn roll_moves_cut_both_clips() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 3.0), (3.0, 3.0)]);
        assert!(roll(&mut p, tid, ids[0], 1.0, None, None).applied());
        let d = durs(&p, tid);
        assert_eq!(d[0], (0.0, 4.0));
        assert_eq!(d[1], (4.0, 2.0));
        // Total length unchanged.
        assert!((d[0].1 + d[1].1 - 6.0).abs() < 1e-9);
    }

    #[test]
    fn roll_backwards_extends_second() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 3.0), (3.0, 3.0)]);
        assert!(roll(&mut p, tid, ids[0], -1.0, None, None).applied());
        let d = durs(&p, tid);
        assert_eq!(d[0], (0.0, 2.0));
        assert_eq!(d[1], (2.0, 4.0));
    }

    #[test]
    fn roll_clamps_to_keep_both_clips_alive() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 3.0), (3.0, 3.0)]);
        assert!(roll(&mut p, tid, ids[0], 100.0, None, None).applied());
        let d = durs(&p, tid);
        assert!(d[0].1 >= MIN_CLIP);
        assert!(d[1].1 >= MIN_CLIP);
    }

    #[test]
    fn slip_changes_only_source_in() {
        let (mut p, tid, ids) = proj_with(&[(2.0, 3.0)]);
        let before = p.track(tid).unwrap().clips[0].clone();
        assert!(slip(&mut p, tid, ids[0], 1.0, Some(100.0)).applied());
        let after = &p.track(tid).unwrap().clips[0];
        assert_eq!(after.start, before.start);
        assert_eq!(after.duration, before.duration);
        assert!((after.source_in - (before.source_in + 1.0)).abs() < 1e-9);
    }

    #[test]
    fn slip_clamps_at_source_zero() {
        let (mut p, tid, ids) = proj_with(&[(2.0, 3.0)]);
        assert!(slip(&mut p, tid, ids[0], -10.0, Some(50.0)).applied());
        assert!(p.track(tid).unwrap().clips[0].source_in >= -1e-9);
    }

    #[test]
    fn slide_moves_clip_and_resizes_neighbours() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 2.0), (2.0, 2.0), (4.0, 2.0)]);
        assert!(slide(&mut p, tid, ids[1], 1.0).applied());
        let d = durs(&p, tid);
        assert_eq!(d[0], (0.0, 3.0));
        assert_eq!(d[1], (3.0, 2.0));
        assert_eq!(d[2], (5.0, 1.0));
        assert!((d.iter().map(|x| x.1).sum::<f64>() - 6.0).abs() < 1e-9);
    }

    #[test]
    fn lift_leaves_gap() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 2.0), (2.0, 2.0), (4.0, 2.0)]);
        assert!(lift(&mut p, tid, ids[1]).applied());
        let d = durs(&p, tid);
        assert_eq!(d, vec![(0.0, 2.0), (4.0, 2.0)]);
    }

    #[test]
    fn insert_pushes_and_splits() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 6.0)]);
        let nid = p.alloc_id();
        let c = Clip::new(nid, "new", MediaRef::file("b.mp4"), 0.0, 1.0);
        insert(&mut p, tid, c, 3.0);
        let d = durs(&p, tid);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0], (0.0, 3.0));
        assert_eq!(d[1], (3.0, 1.0));
        assert_eq!(d[2], (4.0, 3.0));
        let _ = ids;
    }

    #[test]
    fn overwrite_replaces_middle() {
        let (mut p, tid, _ids) = proj_with(&[(0.0, 6.0)]);
        let nid = p.alloc_id();
        let c = Clip::new(nid, "new", MediaRef::file("b.mp4"), 0.0, 2.0);
        overwrite(&mut p, tid, c, 2.0);
        let d = durs(&p, tid);
        // Left remainder, the new clip, right remains covered? 2..4 replaced.
        assert_eq!(d[0], (0.0, 2.0));
        assert_eq!(d[1], (2.0, 2.0));
        assert_eq!(d[2], (4.0, 2.0));
        assert!(d.iter().any(|x| x == &(2.0, 2.0)));
    }

    #[test]
    fn overwrite_covering_everything_leaves_one_clip() {
        let (mut p, tid, _ids) = proj_with(&[(1.0, 2.0)]);
        let nid = p.alloc_id();
        let c = Clip::new(nid, "new", MediaRef::file("b.mp4"), 0.0, 10.0);
        overwrite(&mut p, tid, c, 0.0);
        let d = durs(&p, tid);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0], (0.0, 10.0));
    }

    #[test]
    fn append_places_at_track_end() {
        let (mut p, tid, _ids) = proj_with(&[(0.0, 3.0)]);
        let nid = p.alloc_id();
        let c = Clip::new(nid, "new", MediaRef::file("b.mp4"), 0.0, 2.0);
        append(&mut p, tid, c);
        assert_eq!(durs(&p, tid)[1], (3.0, 2.0));
    }

    #[test]
    fn missing_clip_reports_not_found() {
        let (mut p, tid, _ids) = proj_with(&[(0.0, 3.0)]);
        assert_eq!(
            trim(&mut p, tid, 99999, Edge::Out, 1.0, None),
            EditResult::NotFound
        );
    }

    #[test]
    fn ensure_track_returns_existing() {
        let (mut p, _, _) = proj_with(&[]);
        let a = ensure_track(&mut p, TrackKind::Video);
        let b = ensure_track(&mut p, TrackKind::Video);
        assert_eq!(a, b);
        let audio = ensure_track(&mut p, TrackKind::Audio);
        assert_ne!(a, audio);
        assert_eq!(
            p.track(audio).unwrap().kind,
            TrackKind::Audio
        );
    }

    #[test]
    fn clips_in_range_finds_overlap() {
        let (p, tid, ids) = proj_with(&[(0.0, 2.0), (2.0, 2.0), (4.0, 2.0)]);
        let found = clips_in_range(&p, tid, 1.0, 3.0);
        assert_eq!(found.len(), 2);
        assert!(found.contains(&ids[0]) && found.contains(&ids[1]));
    }

    #[test]
    fn trim_at_higher_speed_consumes_more_source() {
        let (mut p, tid, ids) = proj_with(&[(0.0, 4.0)]);
        p.tracks[0].clips[0].speed = 2.0;
        assert!(trim(&mut p, tid, ids[0], Edge::In, 1.0, None).applied());
        let c = &p.track(tid).unwrap().clips[0];
        // One timeline second at 2x consumes two source seconds.
        assert!((c.source_in - 2.0).abs() < 1e-9);
    }
}
