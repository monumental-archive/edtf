// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pinned hand-worked relation cases (issue #22's test ceremony) across
//! masks, qualifiers, seasons, open/unknown ends, Y-years, sets and
//! datetimes. Property-level invariants live in `src/properties.rs`.

use edtf_core::{Edtf, Modality, ParseError, Relation, Relations};

/// How the date `left` relates to the date `right`.
///
/// # Errors
///
/// One of the two is not EDTF.
fn rel(left: &str, right: &str) -> Result<Relations, ParseError> {
    Ok(Edtf::parse(left)?.relation(&Edtf::parse(right)?))
}

/// Assert the exact possible-set (canonical order) and the definite one.
fn assert_rel(left: &str, right: &str, possible: &[Relation], definite: Option<Relation>) {
    assert_eq!(
        rel(left, right).map(|got| (got.possible().collect(), got.definite())),
        Ok((possible.to_vec(), definite)),
        "possible set and definite relation for {left} vs {right}"
    );
}

use Relation::{After, Before, Contains, Equal, Overlaps, Within};

const ALL: [Relation; 6] = Relation::ALL;

// ------------------------------------------------------------ definite

#[test]
fn issue_example_definitely_before() {
    // latest(1985~) = 1985-12-31 < earliest(199X) = 1990-01-01; the `~`
    // does not move bounds (ISO 8601-2 §8.4.2 NOTE).
    assert_rel("1985~", "199X", &[Before], Some(Before));
    assert_rel("199X", "1985~", &[After], Some(After));
}

#[test]
fn concrete_days() {
    assert_rel("1985-04-12", "1985-04-12", &[Equal], Some(Equal));
    assert_rel("1985-04-12", "1985-04-13", &[Before], Some(Before));
    assert_rel("1985-04-13", "1985-04-12", &[After], Some(After));
    // Qualification is invisible to bounds: still definitely equal.
    assert_rel("1985-04-12?", "1985-04-12~", &[Equal], Some(Equal));
}

#[test]
fn adjacent_years_and_days() {
    assert_rel("1985", "1986", &[Before], Some(Before));
    assert_rel("1985-12-31", "1986-01-01", &[Before], Some(Before));
}

#[test]
fn y_years() {
    assert_rel("Y-20000", "Y20000", &[Before], Some(Before));
    assert_rel("Y20000", "1985", &[After], Some(After));
    // Exponential year with significant digits: 171000000..171999999.
    assert_rel("Y171010000S3", "Y17E7", &[After], Some(After));
}

/// A season can be any part of its year (D12), so it is ordered only against
/// what lies outside that year.
#[test]
fn a_season_is_ordered_by_its_year() {
    assert_rel("2001-21", "2002", &[Before], Some(Before));
    assert_rel("2002-24", "2001-21", &[After], Some(After));
    assert_rel("2001-21", "2001-10", &ALL, None);
    assert_rel("2001-21", "2001-23", &ALL, None);
    // A quarter has its months.
    assert_rel("2001-33", "2001-10", &[Before], Some(Before));
}

#[test]
fn open_ends_can_still_be_definite() {
    // ..1980 ends by 1980-12-31; 1985/.. starts at 1985-01-01.
    assert_rel("../1980", "1985/..", &[Before], Some(Before));
}

#[test]
fn sets_relate_by_their_span() {
    assert_rel("{1667,1668}", "1670", &[Before], Some(Before));
    assert_rel("[1985-04,1985-06]", "1986", &[Before], Some(Before));
}

#[test]
fn same_day_datetimes_are_equal_at_day_granularity() {
    // Bounds are day-granular; time of day refines within the day.
    assert_rel(
        "1985-04-12T10:00:00Z",
        "1985-04-12T23:59:59Z",
        &[Equal],
        Some(Equal),
    );
}

// ------------------------------------------------------------ possible

#[test]
fn issue_example_mask_vs_year() {
    // 198X completions run 1980..1989: before, after and on 1985 are all
    // live, and under region semantics so are containment and overlap —
    // all reported, none asserted.
    assert_rel("198X", "1985", &ALL, None);
}

#[test]
fn year_vs_its_own_month_is_not_definite_containment() {
    // The documented honesty caveat: bounds-interval semantics read `1985`
    // as "sometime during 1985", so containing June is possible, never
    // definite (D23).
    assert_rel("1985", "1985-06", &ALL, None);
}

#[test]
fn year_vs_its_first_day() {
    // A completion of 1985 cannot end before 1985-01-01, so Before is
    // impossible; Within is impossible because the single day has no room.
    assert_rel("1985", "1985-01-01", &[After, Contains, Equal], None);
    assert_rel("1985-01-01", "1985", &[Before, Within, Equal], None);
}

#[test]
fn two_day_region_admits_no_partial_overlap() {
    // Partial overlap needs three distinct days (a1 < p < b2); a two-day
    // interval against itself cannot supply them.
    assert_rel(
        "2004-06-01/2004-06-02",
        "2004-06-01/2004-06-02",
        &[Before, After, Contains, Within, Equal],
        None,
    );
    // A year against itself has plenty of room: everything is possible.
    assert_rel("1985", "1985", &ALL, None);
}

#[test]
fn interval_endpoint_linkage_is_coarsened() {
    // Every true completion of 2004/2005 straddles June 2004, but region
    // semantics only see [2004-01-01, 2005-12-31] ⊇ June (D23).
    assert_rel("2004/2005", "2004-06", &ALL, None);
}

#[test]
fn opposed_open_ends_leave_everything_possible() {
    assert_rel("1985/..", "../1990", &ALL, None);
    assert_rel("XXXX", "1985", &ALL, None);
}

// ------------------------------------------------------------ unknown

#[test]
fn unknown_bound_is_possible_everything() {
    // 1985/ has an unknown end. Its start alone would place it after
    // ../1980, but Unknown propagates as possible-everything, never
    // definite (documented conservatism, D23).
    assert_rel("1985/", "../1980", &ALL, None);
    assert_rel("1985/", "1990", &ALL, None);
    assert_rel("/1985", "1990", &ALL, None);
}

#[test]
fn unknown_end_leaves_a_date_before_the_start_open() {
    // 0000S1 ends before 100X?-0X? starts, so the known bounds alone would
    // place it before the interval. The interval's end is unknown, so every
    // relation stays possible and none is definite (D23 (d)).
    assert_rel("0000S1", "100X?-0X?/", &ALL, None);
    assert_rel("100X?-0X?/", "0000S1", &ALL, None);
}

// ------------------------------------------------------------ API shape

#[test]
fn modalities_and_display() {
    let relations = rel("1985~", "199X").expect("both dates parse");
    assert_eq!(relations.modality(Before), Modality::Definite);
    assert_eq!(relations.modality(After), Modality::Impossible);
    assert!(relations.is_definite(Before));
    assert!(relations.is_possible(Before));
    assert!(relations.is_impossible(Equal));
    assert_eq!(relations.to_string(), "definitely before");

    let all = rel("198X", "1985").expect("both dates parse");
    assert_eq!(
        all.to_string(),
        "possibly before, possibly after, possibly overlaps, \
            possibly contains, possibly within, possibly equal"
    );
}

#[test]
fn converse_pairs() {
    assert_eq!(Before.converse(), After);
    assert_eq!(After.converse(), Before);
    assert_eq!(Contains.converse(), Within);
    assert_eq!(Within.converse(), Contains);
    assert_eq!(Overlaps.converse(), Overlaps);
    assert_eq!(Equal.converse(), Equal);
}

#[test]
fn modality_names_are_lower_case() {
    assert_eq!(Modality::Impossible.as_str(), "impossible");
    assert_eq!(Modality::Possible.as_str(), "possible");
    assert_eq!(Modality::Definite.as_str(), "definite");
}

#[test]
fn a_definite_relation_is_not_impossible() {
    let relations = rel("1985~", "199X").expect("both dates parse");
    assert!(!relations.is_impossible(Before));
    assert!(relations.is_impossible(After));
}

/// Overlap is asked in both directions and either one suffices.
///
/// Here only one partial overlap is feasible — the earlier region may end on
/// the later one's first day, but the later one cannot start first — and the
/// coarsened `Overlaps` still reports it, whichever operand comes first.
#[test]
fn overlap_feasible_in_one_direction_only() {
    let earlier = "1980-01-01/1985-01-01";
    let later = "1985-01-01/1990-12-31";
    for (left, right) in [(earlier, later), (later, earlier)] {
        let relations = rel(left, right).expect("both dates parse");
        assert!(relations.is_possible(Overlaps), "{left} vs {right}");
    }
}
