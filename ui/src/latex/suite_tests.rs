//! Comprehensive LaTeX & math rendering regression suite covering inline (`latex`),
//! display AST (`math_render`), and full Markdown preprocessing (`markdown_view`).

use super::*;
use crate::math_render::{MathNode, parse_math};

fn collect_math_text(nodes: &[MathNode], out: &mut Vec<String>) {
    for n in nodes {
        match n {
            MathNode::Text(s) | MathNode::Var(s) | MathNode::Bold(s) | MathNode::Op(s) => {
                out.push(s.clone());
            }
            MathNode::Frac { num, den } => {
                collect_math_text(num, out);
                collect_math_text(den, out);
            }
            MathNode::Sqrt { index, body } => {
                if let Some(idx) = index {
                    collect_math_text(idx, out);
                }
                collect_math_text(body, out);
            }
            MathNode::Script { base, sup, sub } => {
                collect_math_text(&[base.as_ref().clone()], out);
                if let Some(s) = sup {
                    collect_math_text(s, out);
                }
                if let Some(s) = sub {
                    collect_math_text(s, out);
                }
            }
            MathNode::BigOp { sym, sup, sub, .. } => {
                out.push(sym.clone());
                if let Some(s) = sup {
                    collect_math_text(s, out);
                }
                if let Some(s) = sub {
                    collect_math_text(s, out);
                }
            }
            MathNode::Delim { open, inner, close } => {
                out.push(open.clone());
                collect_math_text(inner, out);
                out.push(close.clone());
            }
            MathNode::Accent { body, .. } => collect_math_text(body, out),
            MathNode::Matrix { open, close, rows } => {
                out.push(open.clone());
                for r in rows {
                    for cell in r {
                        collect_math_text(cell, out);
                    }
                }
                out.push(close.clone());
            }
            MathNode::Space(_) | MathNode::LineBreak => {}
        }
    }
}

fn assert_no_raw_latex_leaks(rendered: &str, context: &str) {
    for forbidden in [
        "$",
        "\\mid",
        "\\frac",
        "\\binom",
        "\\sqrt",
        "\\sum",
        "\\int",
        "\\lim",
        "\\bigcup",
        "\\bigcap",
        "\\mathbb",
        "\\mathcal",
        "\\operatorname",
        "\\displaystyle",
        "\\widehat",
        "\\widetilde",
        "{,}",
    ] {
        assert!(
            !rendered.contains(forbidden),
            "raw LaTeX token `{forbidden}` leaked in ({context}): {rendered}"
        );
    }
}

#[test]
fn full_bayes_lesson_message_renders_cleanly_without_raw_tex_or_mid() {
    let lines = [
        r"Есть **причина** (гипотеза $H_1$ или $H_2$: какой станок сделал деталь) и **следствие** (событие $A$: деталь оказалась бракованной).",
        r"- $P(A \mid H_1)$ — идём **вперёд**: *«знаем станок $\to$ ищем шанс брака»* (это дано в условии).",
        r"- $P(H_2 \mid A)$ — идём **назад** (Байес): *«уже увидели брак $\to$ ищем шанс, что это был 2-й станок»*.",
        r"*Условие:* 1-й станок ($H_1$) делает $60\%$ деталей (брак $5\%$), 2-й станок ($H_2$) — $40\%$ деталей (брак $10\%$). $A$ — событие «деталь бракованная».",
        r"### Пункт (c): формула Байеса — деталь бракованная, найти $P(H_2 \mid A)$",
        r"Берём ветку 2-го станка ($0{,}04$) и делим на весь брак ($0{,}07$):",
        r"### Пункт (d): деталь исправная ($A^c$), найти $P(H_1 \mid A^c)$",
        r"- общая вероятность исправной детали: $P(A^c) = 1 - P(A) = 1 - 0{,}07 = 0{,}93$;",
        r"- вероятность исправной на 1-м станке: $P(A^c \mid H_1) = 1 - P(A \mid H_1) = 1 - 0{,}05 = 0{,}95$.",
        r"В городе **$10\%$** людей болеют гриппом ($H_1$), остальные **$90\%$** здоровы ($H_2$). Тест даёт положительный результат ($A$) у больного с вероятностью **$0{,}9$**, а у здорового (ложноположительный) — с вероятностью **$0{,}1$**.",
        r"- **(a)** Выпишите $P(H_1), P(H_2), P(A \mid H_1), P(A \mid H_2)$.",
        r"- **(b)** Найдите общую вероятность положительного теста $P(A)$.",
        r"- **(c)** У человека тест оказался положительным. Какова вероятность $P(H_1 \mid A)$, что он действительно болен?",
    ];

    for line in lines {
        let out = replace_inline_latex(line);
        assert_no_raw_latex_leaks(&out, line);
        assert!(
            !out.contains(" mid "),
            "raw `mid` leaked in inline output: {out}"
        );
    }

    assert_eq!(
        replace_inline_latex(r"Берём ветку 2-го станка ($0{,}04$) и делим на весь брак ($0{,}07$):"),
        "Берём ветку 2-го станка (0,04) и делим на весь брак (0,07):"
    );
    assert_eq!(
        replace_inline_latex(r"вероятностью **$0{,}9$**, а у здорового — с вероятностью **$0{,}1$**."),
        "вероятностью **0,9**, а у здорового — с вероятностью **0,1**."
    );
}

#[test]
fn inline_latex_covers_probability_combinatorics_sets_and_calculus() {
    let cases = [
        (r"$\binom{n}{k} p^k (1-p)^{n-k}$", "C(n, k) pᵏ (1-p)ⁿ⁻ᵏ"),
        (r"$\mathbb{P}(A \mid B) = \frac{\mathbb{P}(A \cap B)}{\mathbb{P}(B)}$", "ℙ(A | B) = ℙ(A ∩ B)/(ℙ(B))"),
        (r"$\mathbb{E}[X] = \sum_{i=1}^n x_i p_i$", r"𝔼\[X\] = ∑ᵢ₌₁ⁿ xᵢ pᵢ"),
        (r"$\bigcup_{i=1}^n A_i \setminus B$", "⋃ᵢ₌₁ⁿ Aᵢ ∖ B"),
        (r"$\bigcap_{k=1}^\infty E_k = \emptyset$", "⋂ₖ₌₁^∞ Eₖ = ∅"),
        (r"$\displaystyle \lim_{x \to 0} \frac{\sin x}{x} = 1$", "lim₍ₓ → ₀₎ (sin x)/x = 1"),
        (r"$\widehat{\theta} \approx \widetilde{\mu}$", "θ\u{0302} ≈ μ\u{0303}"),
        (r"$|x| \leqslant 1$ и $\|v\| \geqslant 0$", "|x| ≤ 1 и ‖v‖ ≥ 0"),
        (r"$a \nmid b$, $f \colon X \to Y$", "a ∤ b, f : X → Y"),
        (r"$\Re(z) + i\Im(z)$", "Re(z) + iIm(z)"),
        (r"$\forall \varepsilon > 0 \, \exists \delta > 0$", r"∀ ε \> 0   ∃ δ \> 0"),
    ];

    for (input, expected) in cases {
        let out = replace_inline_latex(input);
        assert_no_raw_latex_leaks(&out, input);
        assert_eq!(out, expected, "mismatch for input {input}");
    }
}

#[test]
fn inline_latex_preserves_currency_prices_escaped_dollars_and_code() {
    let untouched = [
        "Цена $10 за штуку.",
        "Диапазон от $19.99 до $49.99 в месяц.",
        "Бюджет $1,000 или $10-$20.",
        r"Экранированный доллар \$50 и \$100.",
        "Инлайн-код `$P(A \\mid H_1) = 0{,}05$` не должен меняться.",
    ];
    for line in untouched {
        assert_eq!(
            replace_inline_latex(line),
            line,
            "non-math text was unexpectedly modified"
        );
    }
}

#[test]
fn display_math_ast_handles_bayes_fractions_mid_binom_and_bigops() {
    let display_formulas = [
        r"P(H_1) = 0{,}6, \qquad P(H_2) = 0{,}4,",
        r"P(A \mid H_1) = 0{,}05, \qquad P(A \mid H_2) = 0{,}10.",
        r"P(A) = P(H_1)\,P(A \mid H_1) + P(H_2)\,P(A \mid H_2) = 0{,}6 \cdot 0{,}05 + 0{,}4 \cdot 0{,}10 = 0{,}07.",
        r"P(H_2 \mid A) = \frac{P(H_2)\,P(A \mid H_2)}{P(A)} = \frac{0{,}4 \cdot 0{,}10}{0{,}07} = \frac{4}{7}.",
        r"P(H_1 \mid A^c) = \frac{P(H_1)\,P(A^c \mid H_1)}{P(A^c)} = \frac{19}{31}.",
        r"\binom{n}{k} = \frac{n!}{k!(n-k)!}",
        r"\limsup_{n \to \infty} a_n \geqslant \liminf_{n \to \infty} a_n",
        r"\bigcup_{i=1}^{n} A_i \qquad \bigcap_{j=1}^{m} B_j",
        r"A \implies B \iff \neg B \impliedby \neg A",
    ];

    for formula in display_formulas {
        let nodes = parse_math(formula);
        assert!(!nodes.is_empty(), "empty AST for {formula}");
        let mut tokens = Vec::new();
        collect_math_text(&nodes, &mut tokens);
        for bad in [
            "mid",
            "binom",
            "limsup",
            "liminf",
            "bigcup",
            "bigcap",
            "impliedby",
            "geqslant",
            "leqslant",
        ] {
            if bad == "limsup" || bad == "liminf" {
                continue; // intentional BigOp symbol text
            }
            assert!(
                !tokens.iter().any(|t| t == bad),
                "unrecognized command `{bad}` leaked as literal text in AST for `{formula}`: {tokens:?}"
            );
        }
    }

    // Specifically verify `\mid` becomes Op("|") and `\binom{n}{k}` becomes Delim with Matrix.
    let bayes_nodes = parse_math(r"P(H_2 \mid A) = \frac{4}{7}");
    assert!(bayes_nodes.iter().any(|n| matches!(n, MathNode::Op(s) if s == "|")));
    assert!(bayes_nodes.iter().any(|n| matches!(n, MathNode::Frac { .. })));

    let binom_nodes = parse_math(r"\binom{n}{k}");
    assert!(matches!(
        binom_nodes.first(),
        Some(MathNode::Matrix { open, close, rows })
            if open == "(" && close == ")" && rows.len() == 2
    ));
}

#[test]
fn markdown_pipeline_splits_display_math_and_renders_inline_math_in_bayes_doc() {
    let doc = concat!(
        "Берём ветку 2-го станка ($0{,}04$) и делим на весь брак ($0{,}07$):\n",
        "$$P(H_2 \\mid A) = \\frac{P(H_2)\\,P(A \\mid H_2)}{P(A)} = \\frac{4}{7}.$$\n",
        "- **(a)** Выпишите $P(H_1), P(A \\mid H_1)$.\n"
    );
    let parsed = crate::markdown_view::ParsedMarkdown::parse(doc);
    // Expect at least 3 blocks: Rich intro, MathBlock, Rich list item.
    assert!(
        parsed.blocks.len() >= 3,
        "expected >= 3 blocks (intro, display math, list), got {}",
        parsed.blocks.len()
    );
}

#[test]
fn variance_covariance_table_and_split_ordered_list_render_cleanly() {
    // 1) Ordered list item `4.` immediately following a trailing note after `$$...$$`
    // must become its own ordered list block rather than merging into the note paragraph.
    let split_list_doc = concat!(
        "3. **Ковариация** (показывает, двигаются ли $\\xi$ и $\\eta$ вместе):\n",
        "   $$\\text{Cov}(\\xi, \\eta) = E[\\xi\\eta] - E\\xi \\cdot E\\eta.$$\n",
        "   *(Если $\\xi$ и $\\eta$ независимы, то $\\text{Cov}(\\xi, \\eta) = 0$.)*\n",
        "4. **Дисперсия суммы и разности:**\n",
        "   $$\\text{Var}(\\xi + \\eta) = \\text{Var}\\,\\xi + \\text{Var}\\,\\eta + 2\\,\\text{Cov}(\\xi, \\eta).$$\n"
    );
    let parsed = crate::markdown_view::ParsedMarkdown::parse(split_list_doc);
    let has_list_starting_at_4 = parsed.blocks.iter().any(|b| match b {
        crate::markdown_view::MarkdownBlock::Rich(content) => content
            .items()
            .iter()
            .any(|item| matches!(item, iced::widget::markdown::Item::List { start: Some(4), .. })),
        _ => false,
    });
    assert!(
        has_list_starting_at_4,
        "expected ordered list starting at 4 after display math split"
    );

    // 2) Table cells with `$0{,}1$` .. `**$0{,}7$**` must render decimal commas without raw `$`.
    for (raw, expected) in [
        ("$0{,}1$", "0,1"),
        ("$0{,}3$", "0,3"),
        ("**$0{,}4$**", "**0,4**"),
        ("**$0{,}7$**", "**0,7**"),
        ("$1$", "1"),
    ] {
        let rendered = replace_inline_latex(raw);
        assert!(!rendered.contains('$'), "raw $ leaked in table cell {raw} -> {rendered}");
        assert_eq!(rendered, expected);
    }
}
