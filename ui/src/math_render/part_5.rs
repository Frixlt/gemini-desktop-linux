#![allow(unused_imports)]
use super::*;

use crate::selectable_text::selectable_text;
use iced::font::{Family, Style, Weight};
use iced::widget::{column, container, row, scrollable, space};
use iced::{Alignment, Background, Color, Element, Fill, Font, Length, Padding};


pub(super) fn map_calligraphic(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'L' => 'ℒ',
            'F' => 'ℱ',
            'H' => 'ℋ',
            'B' => 'ℬ',
            'E' => 'ℰ',
            'M' => 'ℳ',
            'O' => '𝒪',
            _ => c,
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub(super) fn parses_two_story_fractions_and_scripts() {
        let nodes = parse_math(r"\frac{1}{s^2(s^2 + 1)} = \frac{1}{s^2} - \frac{1}{s^2 + 1}.");
        let frac_count = nodes
            .iter()
            .filter(|n| matches!(n, MathNode::Frac { .. }))
            .count();
        assert_eq!(frac_count, 3);
        assert!(nodes.iter().any(|n| matches!(n, MathNode::Op(s) if s == "=")));
        assert!(nodes.iter().any(|n| matches!(n, MathNode::Op(s) if s == "−")));
    }

    #[test]
    pub(super) fn parses_cases_and_big_ops() {
        let nodes = parse_math(r"\sum_{n=0}^{\infty} \frac{x^n}{n!}");
        assert!(matches!(
            nodes.first(),
            Some(MathNode::BigOp {
                sym,
                stacked_limits: true,
                sup: Some(_),
                sub: Some(_),
            }) if sym == "∑"
        ));
    }

    #[test]
    pub(super) fn maps_extended_blackboard_symbols() {
        assert_eq!(map_blackboard("IFADV1"), "𝕀𝔽𝔸𝔻𝕍𝟙");
        let nodes = parse_math(r"\mathbb{I} \mathbb{F} \mathbb{A} \mathbb{D} \mathbb{V} \mathbb{1}");
        let rendered: String = nodes
            .iter()
            .filter_map(|n| match n {
                MathNode::Text(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(rendered, "𝕀𝔽𝔸𝔻𝕍𝟙");
    }

    #[test]
    pub(super) fn operatorname_adds_thin_space_before_identifier_and_handles_star() {
        let nodes = parse_math(r"\operatorname{Var}X");
        assert!(matches!(
            nodes.first(),
            Some(MathNode::Text(s)) if s == "Var\u{2009}"
        ));

        let star_nodes = parse_math(r"\operatorname*{argmax}_x f(x)");
        assert!(matches!(
            star_nodes.first(),
            Some(MathNode::Script { base, .. }) if matches!(base.as_ref(), MathNode::Text(s) if s == "argmax")
        ));
    }

    #[test]
    pub(super) fn estimate_str_width_accounts_for_cyrillic_and_wide_chars() {
        let latin = estimate_str_width("abcdef", 16.0);
        let cyr = estimate_str_width("абвгдш", 16.0);
        let cjk = estimate_str_width("中文测试", 16.0);
        assert!(cyr > latin, "cyrillic width {cyr} should exceed latin {latin}");
        assert!(cjk > estimate_str_width("abcd", 16.0));
    }

    #[test]
    pub(super) fn decimal_comma_braces_omit_trailing_space() {
        let nodes = parse_math(r"3{,}2");
        let rendered: String = nodes
            .iter()
            .filter_map(|n| match n {
                MathNode::Text(s) => Some(s.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(rendered, "3,2");
    }

    #[test]
    pub(super) fn parses_mid_conditional_probability_as_bar_operator() {
        let nodes = parse_math(r"P(A \mid H_1) = 0{,}05");
        assert!(
            nodes.iter().any(|n| matches!(n, MathNode::Op(s) if s == "|")),
            "expected Op(\"|\") in {nodes:?}"
        );
        assert!(
            !nodes.iter().any(|n| matches!(n, MathNode::Text(s) if s == "mid")),
            "unexpected raw mid text in {nodes:?}"
        );
    }
}
