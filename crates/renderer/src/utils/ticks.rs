//! Preismarken: glatte Schritte, einheitliche Nachkommastellen, Grenzen auf den Schritt.
//!
//! Die Achse beschriftet in 1-2-5-Schritten (`1·10ᵏ`, `2·10ᵏ`, `5·10ᵏ`), das Gitter
//! liegt auf denselben Marken, und alle Beschriftungen einer Achse tragen gleich
//! viele Nachkommastellen. Vorher standen sieben gleich verteilte Werte mit festen
//! zwei Stellen am Rand — für Devisen zu grob, und das Gitter lief neben den
//! Beschriftungen her.

/// Wie viele Intervalle die Achse anstrebt.
pub const TARGET_INTERVALS: f64 = 5.0;

/// Eine Preisachse: Marken, Schritt und Nachkommastellen.
#[derive(Debug, Clone, PartialEq)]
pub struct PriceTicks {
    pub step: f64,
    pub values: Vec<f64>,
    pub decimals: usize,
}

/// Der glatte Schritt (1, 2 oder 5 mal Zehnerpotenz) für `range / target`.
pub fn nice_step(range: f64, target_intervals: f64) -> f64 {
    if !(range.is_finite() && range > 0.0) || target_intervals <= 0.0 {
        return 1.0;
    }
    let raw = range / target_intervals;
    let magnitude = 10f64.powf(raw.log10().floor());
    let fraction = raw / magnitude;
    // Übliche Schwellen (1,5 / 3 / 7): rundet zum nächsten glatten Wert statt immer
    // nach oben. Mit „bis 5 → 5, darüber 10“ ergäbe eine Spanne von 0,033 nur drei
    // Marken, weil 5,5 auf 10 springt.
    let nice = if fraction <= 1.5 {
        1.0
    } else if fraction <= 3.0 {
        2.0
    } else if fraction <= 7.0 {
        5.0
    } else {
        10.0
    };
    nice * magnitude
}

/// Obergrenze der Nachkommastellen, die eine Beschriftung je trägt.
pub const MAX_DECIMALS: usize = 8;

/// Nachkommastellen, die `value` braucht (`0.25` → 2, `20` → 0, `105.37` → 2),
/// höchstens [`MAX_DECIMALS`]. Dient für glatte Schritte, Tick-Größen und die aus
/// den Daten abgeleitete Genauigkeit des Instruments.
pub fn decimals_of(value: f64) -> usize {
    if !value.is_finite() || value == value.round() {
        return 0;
    }
    let text = format!("{:.*}", MAX_DECIMALS, value.abs());
    let fraction = text.split_once('.').map_or("", |(_, f)| f);
    fraction.trim_end_matches('0').len()
}

/// Marken innerhalb von `[min, max]`, auf Vielfachen des glatten Schritts.
pub fn price_ticks(min: f64, max: f64, target_intervals: f64) -> PriceTicks {
    stepped_ticks(min, max, nice_step(max - min, target_intervals))
}

/// Wie [`price_ticks`], aber mit einer Tick-Größe (z. B. `0.25` bei Futures): der
/// Schritt ist ein Vielfaches davon, jede Marke liegt auf einem Vielfachen.
pub fn price_ticks_snapped(
    min: f64,
    max: f64,
    target_intervals: f64,
    tick_size: Option<f64>,
) -> PriceTicks {
    let step = nice_step(max - min, target_intervals);
    match tick_size.filter(|t| t.is_finite() && *t > 0.0) {
        Some(tick) => stepped_ticks(min, max, ((step / tick).round().max(1.0)) * tick),
        None => stepped_ticks(min, max, step),
    }
}

/// Marken auf Vielfachen von `step` innerhalb von `[min, max]`.
fn stepped_ticks(min: f64, max: f64, step: f64) -> PriceTicks {
    let decimals = decimals_of(step);
    let mut values = Vec::new();
    if step > 0.0 && max > min {
        let first = (min / step).ceil();
        let last = (max / step).floor();
        let count = (last - first) as i64;
        // Obergrenze gegen Ausreißer (extreme Spannen, NaN-nahe Werte).
        if (0..=200).contains(&count) {
            for i in 0..=count {
                // Aus dem Index multipliziert statt aufsummiert: kein Auseinanderdriften.
                values.push((first + i as f64) * step);
            }
        }
    }
    PriceTicks {
        step,
        values,
        decimals,
    }
}

/// Rundet beide Enden nach außen auf den glatten Schritt, damit die oberste und
/// unterste Gitterlinie am Rand der Zeichenfläche liegen.
pub fn nice_bounds(min: f64, max: f64, target_intervals: f64) -> (f64, f64) {
    if !(min.is_finite() && max.is_finite()) || max <= min {
        return (min, max);
    }
    let step = nice_step(max - min, target_intervals);
    ((min / step).floor() * step, (max / step).ceil() * step)
}

/// Kleinste Stellenzahl (bis [`MAX_DECIMALS`]), bei der benachbarte Marken
/// verschieden beschriftet sind.
pub fn distinguishing_decimals(values: &[f64], at_least: usize) -> usize {
    let mut decimals = at_least;
    while decimals < MAX_DECIMALS
        && values.windows(2).any(|pair| {
            format_price(pair[0], decimals, None) == format_price(pair[1], decimals, None)
        })
    {
        decimals += 1;
    }
    decimals
}

/// Der eine Formatierer für alle Preisbeschriftungen (Achse, Fadenkreuz, letzter
/// Kurs, Preislinien): feste Stellenzahl, auf Wunsch zuvor auf ein Vielfaches von
/// `tick_size` gerundet, mit echtem Minuszeichen (U+2212).
pub fn format_price(value: f64, decimals: usize, tick_size: Option<f64>) -> String {
    let value = match tick_size {
        Some(tick) if tick.is_finite() && tick > 0.0 => (value / tick).round() * tick,
        _ => value,
    };
    let text = format!("{:.*}", decimals, value.abs());
    // `-0.00` ist keine Beschriftung.
    if value < 0.0 && text.chars().any(|c| c.is_ascii_digit() && c != '0') {
        format!("\u{2212}{text}")
    } else {
        text
    }
}

/// Welche Marken beschriftet werden, wenn sie näher als `min_gap_px` beieinander
/// liegen: jede n-te. Das Gitter bleibt an allen Marken.
pub fn label_stride(tick_gap_px: f64, min_gap_px: f64) -> usize {
    if tick_gap_px <= 0.0 || tick_gap_px >= min_gap_px {
        1
    } else {
        (min_gap_px / tick_gap_px).ceil() as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_one_two_or_five_times_a_power_of_ten() {
        assert_eq!(nice_step(100.0, 5.0), 20.0);
        assert_eq!(nice_step(10.0, 5.0), 2.0);
        assert_eq!(nice_step(7.0, 5.0), 1.0);
        assert_eq!(nice_step(0.033, 6.0), 0.005);
        assert_eq!(nice_step(0.012, 5.0), 0.002);
        assert_eq!(nice_step(480.0, 5.0), 100.0);
    }

    #[test]
    fn degenerate_ranges_do_not_panic() {
        assert_eq!(nice_step(0.0, 5.0), 1.0);
        assert_eq!(nice_step(f64::NAN, 5.0), 1.0);
        assert!(price_ticks(5.0, 5.0, 5.0).values.is_empty());
    }

    #[test]
    fn decimals_follow_the_value() {
        assert_eq!(decimals_of(20.0), 0);
        assert_eq!(decimals_of(0.5), 1);
        assert_eq!(decimals_of(0.05), 2);
        assert_eq!(decimals_of(0.0005), 4);
        assert_eq!(decimals_of(105.37), 2);
        assert_eq!(decimals_of(0.1 + 0.2), 1);
        assert_eq!(decimals_of(-2.75), 2);
        assert_eq!(decimals_of(1.123456789012), MAX_DECIMALS);
        assert_eq!(decimals_of(f64::NAN), 0);
    }

    #[test]
    fn explicit_decimals_and_large_values() {
        assert_eq!(format_price(105.37, 0, None), "105");
        assert_eq!(format_price(105.37, 4, None), "105.3700");
        assert_eq!(format_price(1_234_567.891, 2, None), "1234567.89");
        assert_eq!(format_price(-1_234_567.891, 1, None), "\u{2212}1234567.9");
    }

    #[test]
    fn a_tick_size_rounds_labels_to_multiples() {
        assert_eq!(format_price(4501.10, 2, Some(0.25)), "4501.00");
        assert_eq!(format_price(4501.13, 2, Some(0.25)), "4501.25");
        assert_eq!(format_price(-4501.13, 2, Some(0.25)), "\u{2212}4501.25");
        assert_eq!(format_price(0.12, 2, Some(0.0)), "0.12");
    }

    #[test]
    fn snapped_ticks_are_multiples_of_the_tick_size() {
        let t = price_ticks_snapped(100.0, 101.0, 5.0, Some(0.25));
        assert!(t
            .values
            .iter()
            .all(|v| ((v / 0.25).round() * 0.25 - v).abs() < 1e-9));
        assert_eq!(t.step, 0.25);
        assert_eq!(t.decimals, 2);
        // Ein Schritt unter der Tick-Größe wird auf sie angehoben.
        let fine = price_ticks_snapped(100.0, 100.4, 8.0, Some(0.25));
        assert_eq!(fine.step, 0.25);
    }

    #[test]
    fn adjacent_labels_are_made_distinguishable() {
        assert_eq!(distinguishing_decimals(&[1.0, 1.2, 1.4], 0), 1);
        assert_eq!(distinguishing_decimals(&[1.0, 2.0], 0), 0);
        assert_eq!(distinguishing_decimals(&[100.0, 100.004], 1), 3);
    }

    #[test]
    fn ticks_lie_on_multiples_of_the_step_inside_the_range() {
        let ticks = price_ticks(1.0834, 1.0951, 5.0);
        assert_eq!(ticks.step, 0.002);
        assert_eq!(ticks.decimals, 3);
        assert!(ticks.values.iter().all(|v| *v >= 1.0834 && *v <= 1.0951));
        assert_eq!(format_price(ticks.values[0], ticks.decimals, None), "1.084");
        assert_eq!(ticks.values.len(), 6);
    }

    #[test]
    fn ticks_are_computed_from_the_index_and_do_not_drift() {
        let ticks = price_ticks(0.0, 1.0, 10.0);
        assert_eq!(ticks.values.len(), 11);
        assert_eq!(format_price(ticks.values[3], ticks.decimals, None), "0.3");
    }

    #[test]
    fn bounds_round_outward_onto_the_step() {
        let (low, high) = nice_bounds(1.0834, 1.0951, 5.0);
        assert!(low <= 1.0834 && high >= 1.0951);
        let step = nice_step(1.0951 - 1.0834, 5.0);
        assert!(((low / step).round() * step - low).abs() < 1e-12);
    }

    #[test]
    fn a_negative_value_uses_a_real_minus_sign_and_no_negative_zero() {
        assert_eq!(format_price(-2.5, 1, None), "\u{2212}2.5");
        assert_eq!(format_price(-0.0004, 2, None), "0.00");
    }

    #[test]
    fn crowded_labels_are_thinned_not_the_grid() {
        assert_eq!(label_stride(30.0, 14.0), 1);
        assert_eq!(label_stride(7.0, 14.0), 2);
        assert_eq!(label_stride(4.0, 14.0), 4);
    }
}
