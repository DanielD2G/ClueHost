//! Selection in the library lists (Pair's devices, Apps, Settings' categories): moving it
//! with the keyboard, and keeping it on something that exists when the list changes.

/// A keyboard move in a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Prev,
    Next,
    First,
    Last,
}

/// The index `mv` lands on in a list of `len` rows, from `current` (none selected: Next and
/// First land on the first row, Prev and Last on the last). It stops at the ends.
pub fn step(len: usize, current: Option<usize>, mv: Move) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let last = len - 1;
    Some(match (mv, current) {
        (Move::First, _) | (Move::Next, None) => 0,
        (Move::Last, _) | (Move::Prev, None) => last,
        (Move::Prev, Some(i)) => i.min(last).saturating_sub(1),
        (Move::Next, Some(i)) => (i + 1).min(last),
    })
}

/// The item `mv` lands on among `rows`, from `current`.
pub fn step_in<T: PartialEq + Clone>(rows: &[T], current: &T, mv: Move) -> Option<T> {
    let at = rows.iter().position(|r| r == current);
    step(rows.len(), at, mv).map(|i| rows[i].clone())
}

/// What Pair's library list has selected: this PC, the pending request, or a paired device.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PairSel {
    #[default]
    Host,
    Request,
    Device(String),
}

/// Pair's rows top to bottom: THIS PC, PENDING (while a request waits) and PAIRED.
pub fn pair_rows(pending: bool, devices: &[&str]) -> Vec<PairSel> {
    let mut rows = vec![PairSel::Host];
    if pending {
        rows.push(PairSel::Request);
    }
    rows.extend(devices.iter().map(|d| PairSel::Device((*d).to_owned())));
    rows
}

/// The selection once the list changed: a request that's gone or a device that was unpaired
/// falls back to this PC.
pub fn pair_resolve(sel: &PairSel, pending: bool, devices: &[&str]) -> PairSel {
    match sel {
        PairSel::Request if !pending => PairSel::Host,
        PairSel::Device(id) if !devices.contains(&id.as_str()) => PairSel::Host,
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_stop_at_the_ends() {
        assert_eq!(step(3, Some(0), Move::Prev), Some(0));
        assert_eq!(step(3, Some(0), Move::Next), Some(1));
        assert_eq!(step(3, Some(2), Move::Next), Some(2));
        assert_eq!(step(3, Some(2), Move::Prev), Some(1));
        assert_eq!(step(3, Some(1), Move::First), Some(0));
        assert_eq!(step(3, Some(1), Move::Last), Some(2));
    }

    #[test]
    fn steps_from_nothing_or_a_stale_index() {
        assert_eq!(step(0, None, Move::Next), None);
        assert_eq!(step(0, Some(3), Move::Prev), None);
        assert_eq!(step(4, None, Move::Next), Some(0));
        assert_eq!(step(4, None, Move::Prev), Some(3));
        // The list shrank under the selection.
        assert_eq!(step(2, Some(5), Move::Prev), Some(0));
        assert_eq!(step(2, Some(5), Move::Next), Some(1));
    }

    #[test]
    fn pair_rows_put_the_request_between_the_pc_and_the_devices() {
        assert_eq!(pair_rows(false, &[]), [PairSel::Host]);
        assert_eq!(
            pair_rows(true, &["a", "b"]),
            [
                PairSel::Host,
                PairSel::Request,
                PairSel::Device("a".into()),
                PairSel::Device("b".into())
            ]
        );
    }

    #[test]
    fn arrows_walk_pairs_rows() {
        let rows = pair_rows(true, &["a", "b"]);
        let down = step_in(&rows, &PairSel::Host, Move::Next);
        assert_eq!(down, Some(PairSel::Request));
        let down = step_in(&rows, &PairSel::Request, Move::Next);
        assert_eq!(down, Some(PairSel::Device("a".into())));
        let end = step_in(&rows, &PairSel::Host, Move::Last);
        assert_eq!(end, Some(PairSel::Device("b".into())));
        let up = step_in(&rows, &PairSel::Device("a".into()), Move::Prev);
        assert_eq!(up, Some(PairSel::Request));
        // A selection that's no longer listed starts over at the top.
        let gone = step_in(&rows, &PairSel::Device("zz".into()), Move::Next);
        assert_eq!(gone, Some(PairSel::Host));
    }

    #[test]
    fn a_gone_request_or_device_falls_back_to_the_pc() {
        let req = PairSel::Request;
        assert_eq!(pair_resolve(&req, true, &[]), PairSel::Request);
        assert_eq!(pair_resolve(&req, false, &[]), PairSel::Host);
        let dev = PairSel::Device("a".into());
        assert_eq!(pair_resolve(&dev, false, &["a"]), dev);
        assert_eq!(pair_resolve(&dev, false, &["b"]), PairSel::Host);
        assert_eq!(pair_resolve(&PairSel::Host, false, &[]), PairSel::Host);
    }
}
