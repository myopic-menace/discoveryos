//! Formulas as people read them. Models write sums as LaTeX, `\times` and
//! dollar signs and all, and the chat's Markdown reader knows none of it.
//! Prices ("$5 or $10") and code are left as they are.

/// Markdown with its formulas in plain signs: ×, ÷, x², √2, a/b.
pub fn plain(md: &str) -> String {
    if !md.contains('\\') && !md.contains('$') {
        return md.to_string();
    }
    let mut out = String::new();
    // Words gathered up to the next box of code.
    let mut words = String::new();
    let mut fence: Option<&str> = None;
    for line in md.split_inclusive('\n') {
        let t = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| t.starts_with(m));
        if fence.is_none() && mark.is_none() {
            words.push_str(line);
            continue;
        }
        out.push_str(&outside(&std::mem::take(&mut words)));
        out.push_str(line);
        match (fence, mark) {
            (None, m) => fence = m,
            (Some(f), Some(m)) if f == m => fence = None,
            _ => {}
        }
    }
    out.push_str(&outside(&words));
    out
}

/// The same for a voice, which skips signs it has no word for.
pub fn spoken(md: &str) -> String {
    let mut t = plain(md);
    for (a, b) in [("\u{d7}", " times "), ("\u{f7}", " divided by "), ("\u{2248}", " about "), ("\u{2264}", " at most "), ("\u{2265}", " at least "), ("\u{2260}", " is not "), ("\u{b1}", " plus or minus "), ("\u{221a}", " the square root of "), ("\u{b2}", " squared "), ("\u{b3}", " cubed "), ("\\$", "$"), ("\\*", ""), ("\\_", " "), ("\\[", ""), ("\\]", ""), ("\\|", " ")] {
        if t.contains(a) {
            for p in ['.', ',', ')', '?', '!', ':', ';'] {
                t = t.replace(&format!("{a}{p}"), &format!("{}{p}", b.trim_end()));
            }
            t = t.replace(a, b);
        }
    }
    if t == md {
        return t;
    }
    // No double spaces.
    let lines = t.split('\n').map(|l| l.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    lines.collect::<Vec<_>>().join("\n")
}

/// Text between boxes of code; `code` in a line is kept.
fn outside(t: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < t.len() {
        let rest = &t[i..];
        if rest.starts_with('`') {
            let n = rest.len() - rest.trim_start_matches('`').len();
            let ticks = &rest[..n];
            let end = rest[n..].find(ticks).map(|k| n + k + n).unwrap_or(n);
            out.push_str(&rest[..end]);
            i += end;
            continue;
        }
        let before = t[..i].chars().next_back();
        if let Some((inside, n)) = formula(rest, before) {
            out.push_str(&signs(inside));
            i += n;
            continue;
        }
        // A formula whose marks were forgotten.
        if let Some(name) = loose(rest, before) {
            if ["frac", "dfrac", "tfrac", "sqrt", "boxed", "text"].contains(&name) {
                let mut n = name.len() + 1;
                for _ in 0..if name.ends_with("frac") { 2 } else { 1 } {
                    match group(&rest[n..]) {
                        Some((_, k)) => n += k,
                        None => {
                            n = 0;
                            break;
                        }
                    }
                }
                if n > 0 {
                    out.push_str(&signs(&rest[..n]));
                    i += n;
                    continue;
                }
            } else if let Some(s) = sign(name) {
                out.push_str(s);
                i += name.len() + 1;
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
        // "\$5" is a price, and "\\(" isn't a formula.
        if c == '\\' {
            if let Some(n) = t[i..].chars().next().filter(|n| n.is_ascii_punctuation()) {
                out.push(n);
                i += n.len_utf8();
            }
        }
    }
    out
}

/// A sign's name outside a formula: "340 \times 3", never "C:\times".
fn loose(rest: &str, before: Option<char>) -> Option<&str> {
    let after = rest.strip_prefix('\\')?;
    if before.is_some_and(|b| b.is_alphabetic() || matches!(b, '\\' | ':' | '/' | '_' | '.')) {
        return None;
    }
    let n = after.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(after.len());
    let name = &after[..n];
    let known = ["times", "cdot", "div", "approx", "frac", "dfrac", "tfrac", "sqrt", "boxed", "text", "le", "leq", "ge", "geq", "neq", "pm", "rightarrow", "Rightarrow", "to", "pi", "degree", "implies"];
    (known.contains(&name) && !after[n..].starts_with(['\\', '_'])).then_some(name)
}

/// The formula `s` starts with, and how much of `s` it takes up.
fn formula(s: &str, before: Option<char>) -> Option<(&str, usize)> {
    for (a, b) in [("\\[", "\\]"), ("\\(", "\\)"), ("$$", "$$")] {
        if let Some(r) = s.strip_prefix(a) {
            let k = r.find(b)?;
            // A paragraph further on it's something else; "\[1\]" is a bracket.
            let inside = &r[..k];
            let foot = a == "\\[" && !inside.is_empty() && inside.chars().all(|c| c.is_alphanumeric() || c == ' ');
            return (!inside.trim().is_empty() && !inside.contains("\n\n") && !foot).then_some((inside, k + 4));
        }
    }
    let r = s.strip_prefix('$')?;
    // "H$_2$O" and "10$^3$" lean on what stands before them.
    let leans = r.starts_with(['_', '^']);
    if before.is_some_and(char::is_alphanumeric) && !leans || r.starts_with(char::is_whitespace) {
        return None;
    }
    let mut last = '$';
    for (k, c) in r.char_indices() {
        if c == '\n' || c == '`' {
            return None;
        }
        if c == '$' && last != '\\' {
            let next = r[k + 1..].chars().next();
            if last.is_whitespace() || next.is_some_and(char::is_alphanumeric) && !leans {
                return None;
            }
            return is_formula(&r[..k]).then_some((&r[..k], k + 2));
        }
        last = c;
    }
    None
}

/// Between two dollar signs: a formula, or the words between two prices?
fn is_formula(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let command = s.char_indices().any(|(i, c)| c == '\\' && s[i + 1..].starts_with(|n: char| n.is_ascii_alphabetic() || "$%,;{".contains(n)));
    // "$7$" is a number: a price has no second dollar sign.
    let number = s.starts_with(|c: char| c.is_ascii_digit()) && s.ends_with(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
    if command || number || s.contains('^') {
        return true;
    }
    if let Some(low) = s.strip_prefix('_') {
        return low.starts_with('{') && low.ends_with('}') || low.chars().count() == 1;
    }
    let words = s.split(|c: char| !c.is_alphabetic()).any(|w| w.len() > 2);
    let letter = s.chars().any(char::is_alphabetic);
    let sum = s.contains(['=', '+', '*', '/', '<', '>']) || s.contains(" - ");
    !words && (sum || letter && !s.starts_with(|c: char| c.is_ascii_digit()) && !s.contains(' ') || letter && s.len() <= 3)
}

/// What is inside the braces `s` starts with, and where they end.
fn group(s: &str) -> Option<(&str, usize)> {
    if !s.starts_with('{') {
        return None;
    }
    let mut deep = 0;
    let mut skip = false;
    for (i, c) in s.char_indices() {
        match c {
            _ if skip => skip = false,
            '\\' => skip = true,
            '{' => deep += 1,
            '}' => {
                deep -= 1;
                if deep == 0 {
                    return Some((&s[1..i], i + 1));
                }
            }
            _ => {}
        }
    }
    None
}

/// What a sign like ^ or \sqrt is about: braces, a command, or one letter.
fn about(s: &str) -> (&str, usize) {
    let gap = s.len() - s.trim_start_matches(' ').len();
    let s = &s[gap..];
    if let Some((g, n)) = group(s) {
        return (g, gap + n);
    }
    let n = match s.strip_prefix('\\') {
        Some(r) => 1 + r.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(r.len()).max(r.chars().next().map_or(0, |c| c.len_utf8())),
        None => s.chars().next().map_or(0, char::len_utf8),
    };
    (&s[..n], gap + n)
}

/// In brackets, unless it is one number, letter or word.
fn whole(s: &str) -> String {
    let s = s.trim();
    if s.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | ',' | '$' | '%' | '\u{b0}')) {
        s.to_string()
    } else {
        format!("({s})")
    }
}

/// A formula in plain signs, safe inside Markdown.
fn signs(s: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for l in read(s, 0).split('\n') {
        let l = l.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() {
            continue;
        }
        let mut safe = String::new();
        for (i, c) in l.chars().enumerate() {
            if matches!(c, '*' | '_' | '`' | '<' | '[' | ']' | '\\' | '~' | '|') || i == 0 && matches!(c, '-' | '+' | '#' | '>' | '=') {
                safe.push('\\');
            }
            safe.push(c);
        }
        lines.push(safe);
    }
    // Two spaces at the end: a new line in Markdown.
    lines.join("  \n")
}

fn read(s: &str, deep: usize) -> String {
    // Nothing a person reads is nested this far.
    if deep > 12 {
        return s.to_string();
    }
    let read = |s: &str| read(s, deep + 1);
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.chars().next().unwrap_or(' ');
        i += c.len_utf8();
        match c {
            '\n' => out.push(' '),
            '{' | '}' => {}
            '&' => out.push(' '),
            '~' => out.push(' '),
            '^' | '_' => {
                let (a, n) = about(&s[i..]);
                i += n;
                let a = read(a);
                let a = a.trim();
                out.push_str(&if c == '^' { raised(a) } else { lowered(a) });
            }
            '\\' => {
                let after = &s[i..];
                let n = after.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(after.len());
                if n == 0 {
                    let Some(p) = after.chars().next() else { break };
                    i += p.len_utf8();
                    match p {
                        '\\' => out.push('\n'),
                        ',' | ';' | ':' | ' ' => out.push(' '),
                        '!' => {}
                        '|' => out.push('\u{2016}'),
                        p => out.push(p),
                    }
                    continue;
                }
                let name = &after[..n];
                i += n;
                match name {
                    "frac" | "dfrac" | "tfrac" | "cfrac" => {
                        let (a, n) = about(&s[i..]);
                        i += n;
                        let (b, n) = about(&s[i..]);
                        i += n;
                        // "1\frac{1}{2}" is one and a half.
                        if out.ends_with(|c: char| c.is_ascii_digit()) {
                            out.push(' ');
                        }
                        let below = read(b);
                        // Below the line "2a" stays together: 1/(2a).
                        let mixed = below.contains(|c: char| c.is_ascii_digit()) && below.contains(char::is_alphabetic);
                        out.push_str(&format!("{}/{}", whole(&read(a)), if mixed && whole(&below) == below.trim() { format!("({})", below.trim()) } else { whole(&below) }));
                    }
                    "sqrt" => {
                        let mut root = '\u{221a}';
                        if let Some(r) = s[i..].strip_prefix('[') {
                            if let Some(k) = r.find(']') {
                                match r[..k].trim() {
                                    "3" => root = '\u{221b}',
                                    "4" => root = '\u{221c}',
                                    other => out.push_str(&raised(other)),
                                }
                                i += k + 2;
                            }
                        }
                        let (a, n) = about(&s[i..]);
                        i += n;
                        out.push(root);
                        out.push_str(&whole(&read(a)));
                    }
                    "text" | "textbf" | "textit" | "textrm" | "mathrm" | "mathbf" | "mathit" | "operatorname" | "boxed" | "mbox" | "mathbb" | "mathcal" | "underline" => {
                        let (a, n) = about(&s[i..]);
                        i += n;
                        out.push_str(&read(a));
                    }
                    "begin" | "end" => {
                        if let Some((_, n)) = group(&s[i..]) {
                            i += n;
                        }
                        // The columns of an array.
                        if let Some((g, n)) = group(&s[i..]).filter(|(g, _)| g.chars().all(|c| "lcr| ".contains(c))) {
                            if !g.is_empty() {
                                i += n;
                            }
                        }
                    }
                    "left" | "right" | "big" | "Big" | "bigl" | "bigr" | "Bigl" | "Bigr" | "bigg" | "Bigg" | "middle" => {
                        // "\left." is an empty bracket.
                        if s[i..].starts_with('.') && matches!(name, "left" | "right") {
                            i += 1;
                        }
                    }
                    "displaystyle" | "limits" | "nolimits" | "hline" => {}
                    "quad" | "qquad" => out.push_str("   "),
                    "circ" if out.is_empty() => out.push('\u{b0}'),
                    _ => match sign(name) {
                        Some(x) => out.push_str(x),
                        None => {
                            // "\sin x": its own name.
                            out.push_str(name);
                        }
                    },
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn raised(a: &str) -> String {
    const FROM: &str = "0123456789+-=()nixyabcdemkt";
    const TO: &str = "\u{2070}\u{b9}\u{b2}\u{b3}\u{2074}\u{2075}\u{2076}\u{2077}\u{2078}\u{2079}\u{207a}\u{207b}\u{207c}\u{207d}\u{207e}\u{207f}\u{2071}\u{2e3}\u{2b8}\u{1d43}\u{1d47}\u{1d9c}\u{1d48}\u{1d49}\u{1d50}\u{1d4f}\u{1d57}";
    if matches!(a, "\u{b0}" | "\u{2218}") {
        return "\u{b0}".into();
    }
    if matches!(a, "'" | "\u{2032}") {
        return "\u{2032}".into();
    }
    small(a, FROM, TO).unwrap_or_else(|| format!("^{}", whole(a)))
}

fn lowered(a: &str) -> String {
    const FROM: &str = "0123456789+-=()";
    const TO: &str = "\u{2080}\u{2081}\u{2082}\u{2083}\u{2084}\u{2085}\u{2086}\u{2087}\u{2088}\u{2089}\u{208a}\u{208b}\u{208c}\u{208d}\u{208e}";
    small(a, FROM, TO).unwrap_or_else(|| format!("_{}", whole(a)))
}

fn small(a: &str, from: &str, to: &str) -> Option<String> {
    let a: String = a.chars().filter(|c| *c != ' ').collect();
    if a.is_empty() {
        return None;
    }
    a.chars().map(|c| from.chars().position(|f| f == c).and_then(|k| to.chars().nth(k))).collect()
}

fn sign(name: &str) -> Option<&'static str> {
    Some(match name {
        "times" => "\u{d7}",
        "cdot" => "\u{b7}",
        "div" => "\u{f7}",
        "ast" => "*",
        "approx" => "\u{2248}",
        "sim" => "~",
        "equiv" => "\u{2261}",
        "le" | "leq" | "leqslant" => "\u{2264}",
        "ge" | "geq" | "geqslant" => "\u{2265}",
        "ne" | "neq" => "\u{2260}",
        "lt" => "<",
        "gt" => ">",
        "pm" => "\u{b1}",
        "mp" => "\u{2213}",
        "to" | "rightarrow" | "longrightarrow" => "\u{2192}",
        "leftarrow" => "\u{2190}",
        "Rightarrow" | "implies" | "Longrightarrow" => "\u{21d2}",
        "iff" | "Leftrightarrow" => "\u{21d4}",
        "therefore" => "\u{2234}",
        "degree" | "circ" => "\u{b0}",
        "infty" => "\u{221e}",
        "sum" => "\u{2211}",
        "prod" => "\u{220f}",
        "int" => "\u{222b}",
        "partial" => "\u{2202}",
        "nabla" => "\u{2207}",
        "in" => "\u{2208}",
        "notin" => "\u{2209}",
        "cup" => "\u{222a}",
        "cap" => "\u{2229}",
        "subset" => "\u{2282}",
        "subseteq" => "\u{2286}",
        "emptyset" => "\u{2205}",
        "forall" => "\u{2200}",
        "exists" => "\u{2203}",
        "angle" => "\u{2220}",
        "perp" => "\u{22a5}",
        "parallel" => "\u{2225}",
        "prime" => "\u{2032}",
        "ldots" | "dots" | "cdots" | "vdots" => "\u{2026}",
        "mid" | "vert" => "|",
        "lbrace" => "{",
        "rbrace" => "}",
        "langle" => "\u{27e8}",
        "rangle" => "\u{27e9}",
        "lfloor" => "\u{230a}",
        "rfloor" => "\u{230b}",
        "lceil" => "\u{2308}",
        "rceil" => "\u{2309}",
        "checkmark" => "\u{2713}",
        "alpha" => "\u{3b1}",
        "beta" => "\u{3b2}",
        "gamma" => "\u{3b3}",
        "delta" => "\u{3b4}",
        "epsilon" | "varepsilon" => "\u{3b5}",
        "eta" => "\u{3b7}",
        "theta" => "\u{3b8}",
        "lambda" => "\u{3bb}",
        "mu" => "\u{3bc}",
        "nu" => "\u{3bd}",
        "pi" => "\u{3c0}",
        "rho" => "\u{3c1}",
        "sigma" => "\u{3c3}",
        "tau" => "\u{3c4}",
        "phi" | "varphi" => "\u{3c6}",
        "chi" => "\u{3c7}",
        "psi" => "\u{3c8}",
        "omega" => "\u{3c9}",
        "Gamma" => "\u{393}",
        "Delta" => "\u{394}",
        "Theta" => "\u{398}",
        "Lambda" => "\u{39b}",
        "Pi" => "\u{3a0}",
        "Sigma" => "\u{3a3}",
        "Phi" => "\u{3a6}",
        "Psi" => "\u{3a8}",
        "Omega" => "\u{3a9}",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn formulas_read_as_people_write_them() {
        for (a, b) in [
            (r"$2,340 \times (1 - 0.17) = \$2,019.80$  ", "2,340 \u{d7} (1 - 0.17) = $2,019.80  "),
            (r"$\$2,019.80 \times (1 + 0.0825) = \$2,102.43$", "$2,019.80 \u{d7} (1 + 0.0825) = $2,102.43"),
            (r"$$ 17 \times 0.35 = 5.95 $$", "17 \u{d7} 0.35 = 5.95"),
            (r"So \(x^2 + y_1 = \frac{1}{2}\).", "So x\u{b2} + y\u{2081} = 1/2."),
            (r"\[ x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a} \]", "x = (-b \u{b1} \u{221a}(b\u{b2} - 4ac))/(2a)"),
            (r"$x$ and $y$ and $x_i$", "x and y and x\\_i"),
            (r"Let $n = 5$.", "Let n = 5."),
            ("| a | b |\n|---|---|\n| $|x|$ | 1 |", "| a | b |\n|---|---|\n| \\|x\\| | 1 |"),
            (r"H$_2$O, CO$_{2}$ and 10$^3$", "H\u{2082}O, CO\u{2082} and 10\u{b3}"),
            (r"The answer is $7$, or $1,250.50$.", "The answer is 7, or 1,250.50."),
            (r"$1\frac{1}{2}$ cups", "1 1/2 cups"),
            (r"$180^\circ$ or $10^{-3}$ or $e^{q}$", "180\u{b0} or 10\u{207b}\u{b3} or e^q"),
            (r"$$\boxed{42 \text{ eggs}}$$", "42 eggs"),
            (r"12 \times 3 = 36", "12 \u{d7} 3 = 36"),
            (r"about \frac{3}{4} of it", "about 3/4 of it"),
            (r"$\left(a*b\right)$", "(a\\*b)"),
            ("$$\n\\begin{aligned} a &= 1 \\\\ b &= 2 \\end{aligned}\n$$", "a = 1  \nb = 2"),
            (r"$-5 + 3$", "\\-5 + 3"),
            (r"$5 + 3 = 8$", "5 + 3 = 8"),
            (r"$\sqrt[3]{27}$", "\u{221b}27"),
        ] {
            assert_eq!(plain(a), b, "{a}");
        }
    }

    #[test]
    fn prices_paths_and_code_stay_as_they_are() {
        for a in [
            "It costs $5 or $10.",
            "It is $5/month, $5$10 or $5, $10 and 5 $",
            "$_GET,$_POST and $_GET or $_POST",
            "From $5 to $10, about 5$ or 6$.",
            "The $20 one, the $30 one and the 40$ one",
            "between $5-$10 or US$5 and US$6",
            r"C:\times\new and C:\Users\text{1}",
            "`$x^2$` and ``\\frac{1}{2}``",
            "```\n$x^2$ \\times\n```\n",
            "~~~sh\necho $HOME $x$\n~~~",
            "$HOME and $PATH, or $HOME:$PATH",
            "a \\$5 note and a \\$6 one",
            "no math at all",
            "$",
            "$$",
            "$$ not closed \u{e9}",
            r"\[1\] a footnote",
            "\\",
            "a lone ` tick",
        ] {
            assert_eq!(plain(a), a);
        }
    }

    #[test]
    fn halves_of_formulas_never_break_it() {
        let all = "$$\\frac{\\sqrt[3]{\u{e9}^{\\text{a}}}}{b_{\\} \\left. \\begin{array}{cc} \\\\ \\end{array}$$ \\(\\^\\) $\\frac$ \\[\\sqrt[\\] `$x";
        for i in 0..=all.len() {
            for j in i..=all.len() {
                if all.is_char_boundary(i) && all.is_char_boundary(j) {
                    plain(&all[i..j]);
                }
            }
        }
        let deep = format!("${}x$", "\\sqrt{".repeat(5000));
        plain(&deep);
        plain(&format!("${}x{}$", "\\sqrt{".repeat(2000), "}".repeat(2000)));
    }
}
