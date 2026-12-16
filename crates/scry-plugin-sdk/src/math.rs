//! Pure-Rust LaTeX-to-Unicode math expression formatter (`[math]` / `[eqn]`).
//!
//! Wraps [`unicodeit::replace`] with structural TeX handling for display equations
//! (`\boxed`, `\text`/`\mathrm`/`\operatorname`, `\frac`, `\sqrt`, `\binom`,
//! `\overline`/`\bar`, `\left`/`\right`/`\bigl`/`\bigr`, spacing macros, and
//! multi-line `\\` / `aligned`/`align`/`gather`/`cases` environments).

/// Result of formatting a LaTeX math expression into Unicode display text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormattedMath {
    pub text: String,
    pub boxed: bool,
}

/// Formats a raw LaTeX expression (contents inside `[math]...[/math]` or `[eqn]...[/eqn]`)
/// into readable Unicode text without panicking on malformed or unsupported input.
pub fn format_latex_to_unicode(raw: &str, is_display: bool) -> FormattedMath {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return FormattedMath {
            text: String::new(),
            boxed: false,
        };
    }

    let mut boxed = false;
    let mut work = trimmed.to_string();

    // Unwrap outer `\boxed{...}` if the entire expression is boxed.
    if let Some(inner) = strip_outer_command(&work, "\\boxed") {
        boxed = true;
        work = inner.trim().to_string();
    }

    if is_display {
        work = preprocess_display_environments(&work);
    }

    let rendered = format_tex_segment(&work, 0, &mut boxed);
    let cleaned = cleanup_whitespace(&rendered, is_display);

    FormattedMath {
        text: cleaned,
        boxed,
    }
}

/// Maximum recursion depth for nested LaTeX brace/macro unwrapping.
const MAX_TEX_DEPTH: usize = 32;

/// If `s` is exactly `<cmd>{<inner>}` (with balanced braces covering the entire string),
/// returns `Some(<inner>)`.
fn strip_outer_command<'a>(s: &'a str, cmd: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(cmd)?.trim_start();
    if !rest.starts_with('{') {
        return None;
    }
    let (inner, after) = extract_braced_group(rest)?;
    if after.trim().is_empty() {
        Some(inner)
    } else {
        None
    }
}

/// Given `s` starting with `{`, returns `Some((inner_without_braces, remainder_after_closing_brace))`.
fn extract_braced_group(s: &str) -> Option<(&str, &str)> {
    if !s.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some((&s[1..idx], &s[idx + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// Extracts a single TeX argument from `s`: either a `{...}` group or the next single character/command.
fn extract_tex_arg(s: &str) -> Option<(&str, &str)> {
    let trimmed = s.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{') {
        return extract_braced_group(trimmed);
    }
    if let Some(after_slash) = trimmed.strip_prefix('\\') {
        let mut end = 1usize;
        for (idx, ch) in after_slash.char_indices() {
            if ch.is_ascii_alphabetic() {
                end = 1 + idx + ch.len_utf8();
            } else {
                if idx == 0 {
                    end = 1 + ch.len_utf8();
                }
                break;
            }
        }
        return Some((&trimmed[..end], &trimmed[end..]));
    }
    let ch = trimmed.chars().next()?;
    let len = ch.len_utf8();
    Some((&trimmed[..len], &trimmed[len..]))
}

/// Strips `\begin{aligned|align|gather|cases|equation|...}` / `\end{...}` wrappers
/// and converts `\\` line breaks and `&` alignment markers for display equations.
fn preprocess_display_environments(s: &str) -> String {
    let mut out = s.to_string();
    for env in [
        "aligned",
        "align*",
        "align",
        "gather*",
        "gather",
        "gathered",
        "cases",
        "equation*",
        "equation",
        "split",
        "multline*",
        "multline",
    ] {
        out = out.replace(&format!("\\begin{{{env}}}"), "");
        out = out.replace(&format!("\\end{{{env}}}"), "");
    }
    out
}

/// Recursively transforms structural LaTeX constructs while delegating symbols,
/// Greek letters, math alphabets, and scripts to [`unicodeit::replace`].
fn format_tex_segment(input: &str, depth: usize, boxed: &mut bool) -> String {
    if depth >= MAX_TEX_DEPTH {
        return unicodeit::replace(input);
    }

    let mut out = String::with_capacity(input.len());
    let mut raw_buf = String::new();
    let mut rest = input;

    let flush_raw = |raw_buf: &mut String, out: &mut String| {
        if !raw_buf.is_empty() {
            let replaced = apply_unicodeit_with_extras(raw_buf);
            out.push_str(&replaced);
            raw_buf.clear();
        }
    };

    while !rest.is_empty() {
        // Explicit LaTeX line break `\\` (optionally followed by `[spacing]`).
        if let Some(after_br) = rest.strip_prefix("\\\\") {
            flush_raw(&mut raw_buf, &mut out);
            out.push('\n');
            rest = strip_optional_bracket_arg(after_br);
            continue;
        }

        // Escaped punctuation that shouldn't be treated as macros or delimiters.
        if let Some(after) = rest.strip_prefix("\\{") {
            flush_raw(&mut raw_buf, &mut out);
            out.push('{');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\}") {
            flush_raw(&mut raw_buf, &mut out);
            out.push('}');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\|") {
            flush_raw(&mut raw_buf, &mut out);
            out.push('‖');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\%") {
            flush_raw(&mut raw_buf, &mut out);
            out.push('%');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\$") {
            flush_raw(&mut raw_buf, &mut out);
            out.push('$');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\&") {
            flush_raw(&mut raw_buf, &mut out);
            out.push('&');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\_") {
            flush_raw(&mut raw_buf, &mut out);
            out.push('_');
            rest = after;
            continue;
        }

        // Spacing commands.
        if let Some(after) = rest.strip_prefix("\\qquad")
            && !starts_with_ascii_alpha(after)
        {
            flush_raw(&mut raw_buf, &mut out);
            out.push_str("   ");
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\quad")
            && !starts_with_ascii_alpha(after)
        {
            flush_raw(&mut raw_buf, &mut out);
            out.push_str("  ");
            rest = after;
            continue;
        }
        if let Some(after) = rest
            .strip_prefix("\\,")
            .or_else(|| rest.strip_prefix("\\;"))
            .or_else(|| rest.strip_prefix("\\:"))
            .or_else(|| rest.strip_prefix("\\ "))
        {
            flush_raw(&mut raw_buf, &mut out);
            out.push(' ');
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("\\!") {
            flush_raw(&mut raw_buf, &mut out);
            rest = after;
            continue;
        }

        // Alignment marker `&` in display environments.
        if let Some(after) = rest.strip_prefix('&') {
            flush_raw(&mut raw_buf, &mut out);
            out.push_str("  ");
            rest = after;
            continue;
        }

        // Structural macros starting with `\`.
        if rest.starts_with('\\') {
            let cmd = read_command_name(rest);
            let after_cmd = &rest[cmd.len()..];

            match cmd {
                // Delimiter sizing prefixes — strip prefix, keep delimiter.
                "\\left" | "\\right" | "\\bigl" | "\\bigr" | "\\Bigl" | "\\Bigr" | "\\biggl"
                | "\\biggr" | "\\Biggl" | "\\Biggr" | "\\big" | "\\Big" | "\\bigg" | "\\Bigg"
                | "\\middle" => {
                    flush_raw(&mut raw_buf, &mut out);
                    let trimmed_after = after_cmd.trim_start();
                    // `\left.` / `\right.` is an invisible delimiter.
                    if let Some(after_dot) = trimmed_after.strip_prefix('.') {
                        rest = after_dot;
                    } else {
                        rest = trimmed_after;
                    }
                    continue;
                }
                "\\boxed" => {
                    if let Some((inner, rem)) = extract_tex_arg(after_cmd) {
                        flush_raw(&mut raw_buf, &mut out);
                        *boxed = true;
                        out.push_str(&format_tex_segment(inner, depth + 1, boxed));
                        rest = rem;
                        continue;
                    }
                }
                "\\text" | "\\textrm" | "\\textsf" | "\\texttt" | "\\mbox" | "\\hbox" => {
                    if let Some((inner, rem)) = extract_tex_arg(after_cmd) {
                        flush_raw(&mut raw_buf, &mut out);
                        out.push_str(inner);
                        rest = rem;
                        continue;
                    }
                }
                "\\mathrm" | "\\operatorname" | "\\operatorname*" => {
                    let arg_src = after_cmd.strip_prefix('*').unwrap_or(after_cmd);
                    if let Some((inner, rem)) = extract_tex_arg(arg_src) {
                        flush_raw(&mut raw_buf, &mut out);
                        out.push_str(&format_tex_segment(inner, depth + 1, boxed));
                        rest = rem;
                        continue;
                    }
                }
                "\\frac" | "\\dfrac" | "\\tfrac" => {
                    if let Some((num, rem1)) = extract_tex_arg(after_cmd)
                        && let Some((den, rem2)) = extract_tex_arg(rem1)
                    {
                        flush_raw(&mut raw_buf, &mut out);
                        let num_str = format_tex_segment(num, depth + 1, boxed);
                        let den_str = format_tex_segment(den, depth + 1, boxed);
                        let num_simple = is_simple_token(&num_str);
                        let den_simple = is_simple_token(&den_str);
                        if num_simple {
                            out.push_str(&num_str);
                        } else {
                            out.push('(');
                            out.push_str(&num_str);
                            out.push(')');
                        }
                        out.push('/');
                        if den_simple {
                            out.push_str(&den_str);
                        } else {
                            out.push('(');
                            out.push_str(&den_str);
                            out.push(')');
                        }
                        rest = rem2;
                        continue;
                    }
                }
                "\\binom" | "\\dbinom" | "\\tbinom" => {
                    if let Some((n, rem1)) = extract_tex_arg(after_cmd)
                        && let Some((k, rem2)) = extract_tex_arg(rem1)
                    {
                        flush_raw(&mut raw_buf, &mut out);
                        let n_str = format_tex_segment(n, depth + 1, boxed);
                        let k_str = format_tex_segment(k, depth + 1, boxed);
                        out.push_str(&format!("C({n_str}, {k_str})"));
                        rest = rem2;
                        continue;
                    }
                }
                "\\sqrt" => {
                    let (root_opt, arg_src) = extract_optional_bracket_arg(after_cmd);
                    if let Some((rad, rem)) = extract_tex_arg(arg_src) {
                        flush_raw(&mut raw_buf, &mut out);
                        if let Some(root) = root_opt {
                            let root_sup = unicodeit::replace(&format!("^{{{root}}}"));
                            out.push_str(&root_sup);
                        }
                        let rad_str = format_tex_segment(rad, depth + 1, boxed);
                        if is_simple_token(&rad_str) {
                            out.push('√');
                            out.push_str(&rad_str);
                        } else {
                            out.push_str("√(");
                            out.push_str(&rad_str);
                            out.push(')');
                        }
                        rest = rem;
                        continue;
                    }
                }
                "\\overline" | "\\bar" => {
                    if let Some((inner, rem)) = extract_tex_arg(after_cmd) {
                        flush_raw(&mut raw_buf, &mut out);
                        let inner_str = format_tex_segment(inner, depth + 1, boxed);
                        for ch in inner_str.chars() {
                            out.push(ch);
                            if !ch.is_whitespace() {
                                out.push('\u{0304}');
                            }
                        }
                        rest = rem;
                        continue;
                    }
                }
                // Standard upright operator names (pass through without `\`).
                "\\max" | "\\min" | "\\sup" | "\\inf" | "\\lim" | "\\limsup" | "\\liminf"
                | "\\log" | "\\ln" | "\\exp" | "\\sin" | "\\cos" | "\\tan" | "\\cot"
                | "\\sec" | "\\csc" | "\\arcsin" | "\\arccos" | "\\arctan" | "\\sinh"
                | "\\cosh" | "\\tanh" | "\\det" | "\\dim" | "\\ker" | "\\gcd" | "\\arg"
                | "\\deg" | "\\Pr" | "\\hom" | "\\mod" => {
                    flush_raw(&mut raw_buf, &mut out);
                    out.push_str(&cmd[1..]);
                    rest = after_cmd;
                    continue;
                }
                _ => {
                    // Check extra symbol mappings that `unicodeit` doesn't cover.
                    if let Some(sym) = extra_latex_symbol(cmd) {
                        flush_raw(&mut raw_buf, &mut out);
                        out.push_str(sym);
                        rest = after_cmd;
                        continue;
                    }
                }
            }

            // Otherwise keep command in raw_buf for `unicodeit::replace`.
            raw_buf.push_str(cmd);
            rest = after_cmd;
            continue;
        }

        // Advance one UTF-8 char into `raw_buf`.
        if let Some(ch) = rest.chars().next() {
            raw_buf.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }

    flush_raw(&mut raw_buf, &mut out);
    out
}

/// Runs [`unicodeit::replace`] and cleans up any remaining bare `{...}` grouping braces
/// left behind around scripts that Unicode couldn't superscript/subscript directly.
fn apply_unicodeit_with_extras(s: &str) -> String {
    let replaced = unicodeit::replace(s);
    // Clean up `^{...}` / `_{...}` groups that `unicodeit` couldn't map to Unicode scripts
    // (e.g. `_\Omega` -> `_Ω` or `^{\circ x}` -> `^(∘x)`).
    let mut out = String::with_capacity(replaced.len());
    let mut rest = replaced.as_str();
    while !rest.is_empty() {
        if (rest.starts_with("^{") || rest.starts_with("_{"))
            && let Some((inner, rem)) = extract_braced_group(&rest[1..])
        {
            let marker = &rest[..1];
            let trimmed = inner.trim();
            if is_simple_token(trimmed) {
                out.push_str(marker);
                out.push_str(trimmed);
            } else {
                out.push_str(marker);
                out.push('(');
                out.push_str(trimmed);
                out.push(')');
            }
            rest = rem;
            continue;
        }
        if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    out
}

fn extra_latex_symbol(cmd: &str) -> Option<&'static str> {
    match cmd {
        "\\models" => Some("⊨"),
        "\\vdash" => Some("⊢"),
        "\\dashv" => Some("⊣"),
        "\\implies" => Some("⟹"),
        "\\iff" => Some("⟺"),
        "\\impliedby" => Some("⟸"),
        "\\land" => Some("∧"),
        "\\lor" => Some("∨"),
        "\\lnot" | "\\neg" => Some("¬"),
        "\\varnothing" | "\\emptyset" => Some("∅"),
        "\\to" => Some("→"),
        "\\mapsto" => Some("↦"),
        "\\longmapsto" => Some("⟼"),
        "\\prec" => Some("≺"),
        "\\succ" => Some("≻"),
        "\\preceq" => Some("≼"),
        "\\succeq" => Some("≽"),
        "\\colon" => Some(":"),
        "\\dots" | "\\ldots" => Some("…"),
        "\\cdots" => Some("⋯"),
        "\\vdots" => Some("⋮"),
        "\\ddots" => Some("⋱"),
        "\\langle" => Some("⟨"),
        "\\rangle" => Some("⟩"),
        "\\lfloor" => Some("⌊"),
        "\\rfloor" => Some("⌋"),
        "\\lceil" => Some("⌈"),
        "\\rceil" => Some("⌉"),
        "\\setminus" => Some("∖"),
        "\\subseteq" => Some("⊆"),
        "\\supseteq" => Some("⊇"),
        "\\subset" => Some("⊂"),
        "\\supset" => Some("⊃"),
        "\\notin" => Some("∉"),
        "\\mid" => Some("∣"),
        "\\parallel" => Some("∥"),
        "\\perp" => Some("⊥"),
        "\\top" => Some("⊤"),
        "\\bot" => Some("⊥"),
        "\\aleph" => Some("ℵ"),
        "\\beth" => Some("ℶ"),
        "\\hbar" => Some("ℏ"),
        "\\ell" => Some("ℓ"),
        "\\Re" => Some("ℜ"),
        "\\Im" => Some("ℑ"),
        "\\wp" => Some("℘"),
        _ => None,
    }
}

fn read_command_name(s: &str) -> &str {
    debug_assert!(s.starts_with('\\'));
    let mut end = 1usize;
    for (idx, ch) in s[1..].char_indices() {
        if ch.is_ascii_alphabetic() {
            end = 1 + idx + ch.len_utf8();
        } else {
            if idx == 0 {
                end = 1 + ch.len_utf8();
            }
            break;
        }
    }
    &s[..end]
}

fn starts_with_ascii_alpha(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
}

fn strip_optional_bracket_arg(s: &str) -> &str {
    // Only consume `[spacing]` on the SAME line (horizontal whitespace only, no `\n` inside),
    // so `\\\n[c, d] &= e` does not swallow `[c, d]` from the next line.
    let trimmed = s.trim_start_matches([' ', '\t']);
    if let Some(rest) = trimmed.strip_prefix('[')
        && let Some(close) = rest.find(']')
        && !rest[..close].contains('\n')
    {
        return &rest[close + 1..];
    }
    s
}

fn extract_optional_bracket_arg(s: &str) -> (Option<&str>, &str) {
    let trimmed = s.trim_start();
    if let Some(rest) = trimmed.strip_prefix('[')
        && let Some(close) = rest.find(']')
    {
        return (Some(&rest[..close]), &rest[close + 1..]);
    }
    (None, s)
}

fn is_simple_token(s: &str) -> bool {
    let trimmed = s.trim();
    !trimmed.is_empty()
        && !trimmed.chars().any(|c| {
            c.is_whitespace() || matches!(c, '+' | '-' | '=' | ',' | ';' | '/' | '(' | ')')
        })
}

fn cleanup_whitespace(s: &str, is_display: bool) -> String {
    if is_display {
        s.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        s.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sci_post_17115146_inline_and_display_equations() {
        // Inline `[math]` samples from /sci/thread/17114716#p17115146
        assert_eq!(format_latex_to_unicode("I_0", false).text, "I₀");
        assert_eq!(format_latex_to_unicode(r"x \in \mathbb{N}", false).text, "x ∈ ℕ");
        assert_eq!(
            format_latex_to_unicode(r"\mathcal{U}_0 = U(\emptyset)", false).text,
            "𝒰₀ = U(∅)"
        );
        assert_eq!(
            format_latex_to_unicode(r"\mathrm{crit}(j) > \mathrm{rank}(x)", false).text,
            "crit(j) > rank(x)"
        );
        assert_eq!(
            format_latex_to_unicode(r"M = B(10^{100}, 10^{100})", false).text,
            "M = B(10¹⁰⁰, 10¹⁰⁰)"
        );

        // Display `[eqn]` samples from /sci/thread/17114716#p17115146
        let eq1 = format_latex_to_unicode(
            r"(\mathcal{U}_x, \in) \models^x \exists! v \in \omega,\, \phi(v) \quad \text{and} \quad (\mathcal{U}_x, \in) \models^x \phi(\overline{n}).",
            true,
        );
        assert!(!eq1.boxed);
        assert!(eq1.text.contains("𝒰ₓ"), "got: {}", eq1.text);
        assert!(eq1.text.contains("⊨ˣ"), "got: {}", eq1.text);
        assert!(eq1.text.contains("∃!"), "got: {}", eq1.text);
        assert!(eq1.text.contains("and"), "got: {}", eq1.text);
        assert!(eq1.text.contains("n\u{0304}"), "got: {}", eq1.text);

        let eq2 = format_latex_to_unicode(r"F(x) = 1 + \max\bigl(0 \cup D(x)\bigr).", true);
        assert_eq!(eq2.text, "F(x) = 1 + max(0 ∪ D(x)).");

        let eq3 = format_latex_to_unicode(r"\boxed{\mathfrak{N}_{\Omega} = B(M, M).}", true);
        assert!(eq3.boxed, "outer \\boxed must set boxed = true");
        assert!(eq3.text.contains('𝔑'), "got: {}", eq3.text);
        assert!(eq3.text.contains('Ω'), "got: {}", eq3.text);
        assert!(eq3.text.contains("= B(M, M)."), "got: {}", eq3.text);
    }

    #[test]
    fn formats_fractions_roots_binomials_multiline_and_handles_malformed_safely() {
        assert_eq!(format_latex_to_unicode(r"\frac{a}{b}", false).text, "a/b");
        assert_eq!(
            format_latex_to_unicode(r"\frac{x + 1}{y - 2}", false).text,
            "(x + 1)/(y \u{2212} 2)"
        );
        assert_eq!(format_latex_to_unicode(r"\sqrt{x+1}", false).text, "√(x+1)");
        assert_eq!(format_latex_to_unicode(r"\binom{n}{k}", false).text, "C(n, k)");

        let multi = format_latex_to_unicode(
            r"\begin{aligned} a &= b + c \\ d &= e + f \end{aligned}",
            true,
        );
        assert_eq!(multi.text.lines().count(), 2);

        // `\\` followed by newline and `[c, d]` on the next line must NOT swallow `[c, d]`
        let next_line_bracket = format_latex_to_unicode("a &= b \\\\\n[c, d] &= e", true);
        assert!(
            next_line_bracket.text.contains("[c, d]"),
            "got: {}",
            next_line_bracket.text
        );

        // Malformed / unclosed braces / unknown macros never panic
        let weird = format_latex_to_unicode(r"\unknownmacro{unclosed \frac{1}", false);
        assert!(weird.text.contains("unknownmacro"));
    }
}
