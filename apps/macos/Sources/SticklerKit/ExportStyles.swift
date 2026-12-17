import AppKit
import SticklerCore

/// The two stylesheets an exported PDF or HTML note is styled with: Stickler's own, which turns
/// a note's parts into things a page can show (list markers, checkboxes, indentation, image
/// alignment, where pages may break), and then the user's, at the path set in Settings, which
/// sets the typography and can override anything.
enum ExportStyles {
    static let defaultPath = "~/.stickler/stickler-pdf.css"

    /// Stands in for the stylesheet path in Settings, for checks.
    nonisolated(unsafe) static var stylesheetOverride: URL?

    /// Where the user's stylesheet is, from Settings.
    static var stylesheetURL: URL {
        stylesheetOverride
            ?? URL(fileURLWithPath: (Settings.shared.pdfStylesheetPath as NSString).expandingTildeInPath).standardizedFileURL
    }

    /// Makes the user's stylesheet, filled with the defaults, if there isn't one. Returns where it is.
    @discardableResult
    static func ensureStylesheet(at url: URL = stylesheetURL) throws -> URL {
        guard !FileManager.default.fileExists(atPath: url.path) else { return url }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try defaultUserCSS.write(to: url, atomically: true, encoding: .utf8)
        return url
    }

    /// The user's stylesheet, made first if need be. The defaults stand in if it can't be read.
    static func userCSS(at url: URL = stylesheetURL) -> String {
        guard let url = try? ensureStylesheet(at: url), let css = try? String(contentsOf: url, encoding: .utf8) else {
            return defaultUserCSS
        }
        return css
    }

    /// Shows the user's stylesheet in the Finder, making it first if need be.
    @MainActor
    static func revealStylesheet() {
        do {
            let url = try ensureStylesheet()
            NSWorkspace.shared.activateFileViewerSelecting([url])
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Both stylesheets, in the order they apply.
    static func stylesheets(userCSS: String = userCSS()) -> [String] { [base, userCSS] }

    // MARK: Paper

    static let letter = NSSize(width: 612, height: 792)
    static let a4 = NSSize(width: 595.28, height: 841.89)

    /// Countries and regions that use Letter paper; everywhere else uses A4.
    private static let letterRegions: Set<String> = ["US", "CA", "MX", "CL", "CO", "CR", "DO", "GT", "HN", "NI", "PA",
                                                      "PH", "PR", "SV", "VE", "BZ"]

    static func defaultPaperSize(for locale: Locale = .current) -> NSSize {
        guard let region = locale.region?.identifier else { return a4 }
        return letterRegions.contains(region) ? letter : a4
    }

    private static let namedSizes: [String: NSSize] = [
        "letter": letter, "legal": NSSize(width: 612, height: 1008), "tabloid": NSSize(width: 792, height: 1224),
        "a3": NSSize(width: 841.89, height: 1190.55), "a4": a4, "a5": NSSize(width: 419.53, height: 595.28),
        "a6": NSSize(width: 297.64, height: 419.53), "b5": NSSize(width: 498.9, height: 708.66),
    ]

    /// The paper a `--paper-size` value asks for: `auto` (Letter or A4, by region), a name
    /// (`letter`, `legal`, `tabloid`, `a3`–`a6`, `b5`), or a width and height (`6in 9in`, `148mm 210mm`),
    /// any of them followed by `landscape` or `portrait`. Anything else is `auto`.
    static func paperSize(_ value: String, locale: Locale = .current) -> NSSize {
        var words = value.lowercased().replacingOccurrences(of: "\"", with: "").replacingOccurrences(of: "'", with: "")
            .split(whereSeparator: { $0 == " " || $0 == "\t" || $0 == "\n" }).map(String.init)
        var landscape = false
        if let last = words.last, last == "landscape" || last == "portrait" {
            landscape = last == "landscape"
            words.removeLast()
        }
        var size = defaultPaperSize(for: locale)
        if words.count == 1, let named = namedSizes[words[0]] {
            size = named
        } else if words.count == 2, let width = length(words[0]), let height = length(words[1]), width > 0, height > 0 {
            size = NSSize(width: width, height: height)
        }
        let long = max(size.width, size.height), short = min(size.width, size.height)
        if words.count == 2 { return landscape ? NSSize(width: long, height: short) : size }
        return landscape ? NSSize(width: long, height: short) : NSSize(width: short, height: long)
    }

    /// A CSS length in points: `in`, `mm`, `cm`, `pt`, `pc` or `px` (a 96th of an inch).
    private static func length(_ text: String) -> CGFloat? {
        let units: [(String, CGFloat)] = [("in", 72), ("mm", 72 / 25.4), ("cm", 72 / 2.54), ("pt", 1), ("pc", 12), ("px", 0.75)]
        for (unit, scale) in units where text.hasSuffix(unit) {
            return Double(text.dropLast(unit.count)).map { CGFloat($0) * scale }
        }
        return nil
    }

    // MARK: Stickler's stylesheet

    /// Stickler's own stylesheet: the fonts chosen in Settings, then the rules that set out a note's parts.
    static var base: String {
        let settings = Settings.shared
        func family(_ name: String?, _ fallback: String) -> String {
            guard let name else { return fallback }
            return "\"\(name.replacingOccurrences(of: "\"", with: ""))\", " + fallback
        }
        let fonts = """
        /* Stickler's stylesheet. It comes first, so the user's stylesheet overrides any of it. */

        :root {
          /* The typefaces chosen in Stickler's Settings. */
          --font-sans: \(family(settings.sansFamily, "-apple-system, \"Helvetica Neue\", Helvetica, Arial, sans-serif"));
          --font-serif: \(family(settings.serifFamily, "\"New York\", ui-serif, Georgia, \"Times New Roman\", serif"));
          --font-mono: \(family(settings.monoFamily, "ui-monospace, \"SF Mono\", Menlo, monospace"));
          --font-code: \(family(settings.codeFamily, "ui-monospace, \"SF Mono\", Menlo, monospace"));
        }

        """
        return fonts + baseRules
    }

    private static let baseRules = #"""
    :root {
      /* The note's own typeface (Sans-Serif, Serif or Monospaced, as chosen for the note). */
      --note-font: var(--font-sans);
      --indent-step: 1.6em;
      --marker-gap: 0.45em;
      --highlight-yellow: #FFEF8A;
      --highlight-green: #C9F2C0;
      --highlight-blue: #CDE3FF;
      --highlight-pink: #FFD3E2;
      --highlight-purple: #E6D7FF;
      --paper-size: auto;
      -webkit-print-color-adjust: exact;
      print-color-adjust: exact;
    }

    *, *::before, *::after { box-sizing: border-box; }
    html, body { margin: 0; padding: 0; }

    .note {
      font-family: var(--note-font);
      overflow-wrap: break-word;

      &[data-font="serif"] { --note-font: var(--font-serif); }
      &[data-font="mono"] { --note-font: var(--font-mono); }

      /* Indentation that has no list item or line above it to hang from. */
      & [data-indent] { margin-left: calc(var(--indent, 0) * var(--indent-step)); }
      & .indented { margin-left: var(--indent-step); }

      & h1, & h2, & h3, & h4, & h5, & h6, & .note-title, & .done-header { break-after: avoid; break-inside: avoid; }

      /* WebKit doesn't always keep a heading with what follows it, so each heading takes room
         for a few lines after it that it gives back straight away: one that would sit at the
         foot of a page goes over to the next with them. --keep-with-next sets how much. */
      & h1, & h2, & h3, & h4, & h5, & h6, & .done-header {
        &::after {
          content: "";
          display: block;
          height: var(--keep-with-next, 4.5em);
          margin-bottom: calc(-1 * var(--keep-with-next, 4.5em));
        }
      }

      & .list { padding-left: var(--indent-step); }
      & li { break-inside: avoid-page; }
      & li > .list, & li > .indented, & li > p, & li > blockquote, & li > pre, & li > table, & li > figure { break-inside: auto; }

      /* Checklist items: the box hangs where a bullet would. */
      & li.task {
        list-style: none;
        position: relative;

        & > .checkbox {
          position: absolute;
          left: calc(-1 * var(--indent-step) + 0.1em);
          top: 0.22em;
        }
      }

      /* In a table's cell, it's before the text. */
      & :is(td, th).task > .checkbox {
        display: inline-block;
        position: relative;
        margin-right: 0.4em;
        vertical-align: -0.1em;
      }

      & .task {
        & > .checkbox {
          width: 0.82em;
          height: 0.82em;
          border: 0.09em solid currentColor;
          border-radius: 0.18em;
        }

        &.checked > .checkbox::after {
          content: "";
          position: absolute;
          left: 0.22em;
          top: 0.04em;
          width: 0.22em;
          height: 0.44em;
          border: solid currentColor;
          border-width: 0 0.1em 0.1em 0;
          transform: rotate(45deg);
        }
      }

      /* Numbered items: Stickler works out each label (3., c), (iii)…), which hangs to the left. */
      & li.numbered-item {
        list-style: none;
        position: relative;

        & > .marker {
          position: absolute;
          right: calc(100% + var(--marker-gap));
          white-space: nowrap;
          font-variant-numeric: tabular-nums;
        }

        & > .marker.circle, & > .marker.square {
          border: 0.07em solid currentColor;
          padding: 0 0.3em;
          line-height: 1.2;
          font-size: 0.85em;
        }

        & > .marker.circle { border-radius: 1em; }
        & > .marker.square { border-radius: 0.15em; }
      }

      & code, & pre { font-family: var(--font-code); }
      & pre.code-block { white-space: pre-wrap; tab-size: 4; }
      & pre.code-block code { font-size: inherit; background: none; padding: 0; }

      & blockquote { margin-left: 0; margin-right: 0; }

      & mark { color: inherit; background: var(--highlight-yellow); }
      & mark.green { background: var(--highlight-green); }
      & mark.blue { background: var(--highlight-blue); }
      & mark.pink { background: var(--highlight-pink); }
      & mark.purple { background: var(--highlight-purple); }

      & img { max-width: 100%; height: auto; break-inside: avoid; }
      & img[data-background="white"] { background: #FFFFFF; }
      & img[data-background="light"] { background: #DBDBDB; }
      & img[data-background="gray"] { background: #8C8C8C; }
      & img[data-background="dark"] { background: #383838; }
      & img[data-background="black"] { background: #000000; }

      & figure.image {
        margin-left: 0;
        margin-right: 0;
        break-inside: avoid;

        & img { display: block; max-width: min(100%, var(--max-width, 100%)); }
        &.center img { margin-left: auto; margin-right: auto; }
        &.right img { margin-left: auto; }
      }

      & .link .icon { height: 1em; width: auto; vertical-align: -0.14em; margin-right: 0.25em; }

      & table.table {
        border-collapse: collapse;
        max-width: 100%;

        & thead { display: table-header-group; }
        & tr { break-inside: avoid; }
        & .cell-image { display: block; max-width: 100%; }
      }

      /* :toc, a list of links to the headings. */
      & nav.widget.toc {
        & ul { list-style: none; margin: 0; padding: 0; }
        & li.level-2 { padding-left: 1.2em; }
        & li.level-3 { padding-left: 2.4em; }
        & a { color: inherit; text-decoration: none; }
      }

      /* Widgets that only mean something in the app. */
      & .widget.math, & .widget.end, & .widget.paste { display: none; }
    }
    """#

    // MARK: The user's stylesheet

    /// What a new user stylesheet holds: every part of an exported note, with a style to start from.
    static let defaultUserCSS = #"""
    /*
     * Stickler PDF stylesheet
     * =======================
     *
     * This stylesheet styles notes exported as PDF or HTML from Stickler. Change anything you
     * like: your changes are used the next time you export. Delete this file to get the
     * defaults back; Stickler writes a fresh copy the next time it needs one. You can move it
     * by choosing another file in Stickler › Settings › Export.
     *
     * It's applied after Stickler's own stylesheet, which lays out the parts of a note (list
     * markers, checkboxes, indentation, images) and sets the fonts from Settings as
     * --font-sans, --font-serif, --font-mono and --font-code, and the note's own as --note-font.
     * Anything here wins over it.
     *
     * It's written with nested CSS: inside a rule, `& h1 { … }` styles the h1s within it, and
     * `&.checked { … }` styles the element itself when it also has the class `checked`.
     *
     *
     * How an exported note is put together
     * ------------------------------------
     *
     * <article class="note" data-color="yellow" data-font="sans">
     *     data-color: yellow, coral, peach, mint, sage, fog, storm, dusk, blossom, clay or chalk
     *     data-font: sans, serif or mono
     *   <header class="note-title">           a title set by hand, if the note has one
     *   <h1 id="…">, <h2> … <h6>             # headings (the id is the heading's link name)
     *   <p>                                   a line of text
     *   <div class="indented">                lines indented under a line or a heading
     *   <ul class="list">                     a list of bullets and checklist items, which may be mixed
     *     <li class="bullet">                 • a bullet
     *     <li class="task">                   [ ] a checklist item
     *     <li class="task checked">           [x] a checked one
     *       <span class="checkbox">           its box
     *       <span class="task-text">          its text
     *   <ol class="list numbered">            a numbered list
     *     <li class="numbered-item" value="3">
     *       <span class="marker">3.</span>    its label: 3., c), (iii)… (or "marker circle", "marker square")
     *       <span class="item-text">          its text
     *     Items nested under an item are a list inside its <li>.
     *   <p class="done-header">               a smart checklist's Done section
     *   <blockquote> <p>                      > quotes; a quote nested deeper is a blockquote inside it
     *   <pre class="code-block" data-language="swift"><code>   a ``` code block
     *   <table class="table"> <thead> <th>, <tbody> <td>       a table (its first row is the header)
     *   <figure class="image left|center|right"> <img>          an image on a line of its own
     *     <img data-background="white|light|gray|dark|black">   one with a backdrop set
     *   <hr>                                  :hr, or --- in Markdown
     *   <div class="widget sum" data-direction="both|down|up">
     *     <span class="label">Sum</span> <span class="value">42</span>
     *   <div class="widget wc">               <span class="value">120</span> <span class="label">words</span>
     *   <div class="widget math|end|paste">   hidden by Stickler's stylesheet; show with display: block
     *   <span class="widget paste" data-direction="down|up|left|right">   a :paste in a table cell; hidden likewise
     *   Elements indented without a line above them have data-indent="2" and --indent: 2.
     *
     * Within a line:
     *   <strong>, <em>, <s>                   bold, italic, strikethrough
     *   <mark class="yellow|green|blue|pink|purple">   highlights
     *   <code>                                `inline code`
     *   <a class="link chip web">             a link chip (with <img class="icon"> when it has one)
     *   <a class="link chip note">            a link to another note (it opens in Stickler)
     *   <a class="link chip heading">         a link to a heading in this note
     *   <a class="link url">                  a web address written out
     *   <span class="tag">#name</span>        a tag
     *   <time class="stamp now|today">        a date stamp
     *   <span class="math-answer">            the answer to a `… =` line under a :math widget
     *
     * The page's <html> element has --note-color, the note's paper color.
     */


    /* ---------------------------------------------------------------- Paper and page */

    :root {
      /*
       * The paper. auto picks Letter or A4 for your region. Or use letter, legal, tabloid,
       * a3, a4, a5, a6 or b5, or a size like 6in 9in or 148mm 210mm, followed by landscape
       * if you like: a4 landscape. (Browsers ignore @page { size }, so it's set here.)
       */
      --paper-size: auto;

      /* Colors used below. */
      --ink: #1C1C1E;
      --ink-soft: #55555A;
      --ink-faint: #8E8E93;
      --rule: #D1D1D6;
      --code-background: #F4F4F6;
      --link: #1D5FBF;

      /* The rhythm of the page. */
      --text-size: 10.5pt;
      --line-height: 1.5;
      --space: 0.3em;           /* between lines of text (a note's lines are often short) */
      --block-space: 1em;       /* around tables, code, quotes and images */
      --keep-with-next: 4.5em;  /* how much of what follows a heading must fit on its page */

      /* Highlight colors. */
      --highlight-yellow: #FFEF8A;
      --highlight-green: #C9F2C0;
      --highlight-blue: #CDE3FF;
      --highlight-pink: #FFD3E2;
      --highlight-purple: #E6D7FF;
    }

    @page {
      margin: 0.9in 1in 1in;
    }

    body {
      /* Paint the page the note's color instead of white: */
      /* background: var(--note-color); */
      background: white;
      color: var(--ink);
    }


    /* ---------------------------------------------------------------- The note */

    .note {
      /* The note's typeface. For one face whatever the note uses, set a family here instead,
         such as var(--font-serif) or "Charter", serif. */
      font-family: var(--note-font);
      font-size: var(--text-size);
      line-height: var(--line-height);
      font-kerning: normal;
      font-variant-ligatures: common-ligatures;
      hyphens: auto;
      orphans: 2;
      widows: 2;

      /* A title set by hand for the note. */
      & .note-title {
        font-size: 2em;
        font-weight: 700;
        line-height: 1.15;
        letter-spacing: -0.01em;
        margin: 0 0 0.8em;
      }

      /* ------------------------------------------------ Headings */

      & h1, & h2, & h3, & h4, & h5, & h6 {
        line-height: 1.2;
        font-weight: 700;
        hyphens: manual;
      }

      & h1 {
        font-size: 1.75em;
        letter-spacing: -0.01em;
        margin: 1.4em 0 0.5em;
      }

      & h2 {
        font-size: 1.3em;
        margin: 1.4em 0 0.45em;
      }

      & h3 {
        font-size: 1.08em;
        margin: 1.3em 0 0.35em;
      }

      & h4, & h5, & h6 {
        margin: 1.2em 0 0.3em;
      }

      & h4 { font-size: 1em; }
      & h5 { font-size: 0.9em; }
      & h6 { font-size: 0.85em; }

      /* No space above the first thing on the page. */
      & > :first-child { margin-top: 0; }

      /* ------------------------------------------------ Text */

      & p {
        margin: 0 0 var(--space);
      }

      & .indented {
        /* margin-left: var(--indent-step); */
      }

      & strong { font-weight: 700; }
      & em { font-style: italic; }

      & s {
        color: var(--ink-faint);
        text-decoration-thickness: 0.06em;
      }

      & mark {
        padding: 0 0.1em;
        border-radius: 0.15em;
      }

      & code {
        font-size: 0.88em;
        background: var(--code-background);
        padding: 0.08em 0.3em;
        border-radius: 0.25em;
      }

      & .tag {
        color: var(--ink-soft);
        font-weight: 500;
      }

      & .stamp {
        font-variant-numeric: tabular-nums;
      }

      & .math-answer {
        font-weight: 600;
        color: var(--ink-soft);
      }

      /* ------------------------------------------------ Links */

      & a.link {
        color: var(--link);
        text-decoration: underline;
        text-decoration-thickness: 0.06em;
        text-underline-offset: 0.15em;

        /* A link chip's icon. Hidden here; remove this to show it before the link. */
        & .icon { display: none; }

        /* A link to another note opens it in Stickler. */
        &.note { }

        /* A link to a heading in this note jumps to it. */
        &.heading { }
      }

      /* ------------------------------------------------ Lists */

      & .list {
        margin: 0 0 var(--space);
        padding-left: var(--indent-step);

        /* Lists nested in a list. */
        & .list { margin: var(--space) 0 0; }

        & li {
          margin: 0 0 calc(var(--space) * 0.6);
        }

        & li.bullet {
          list-style-type: disc;

          & li.bullet { list-style-type: circle; }
        }

        /* Checklist items, in lists and in tables' cells. */
        & .task {
          & > .checkbox {
            color: var(--ink-soft);
          }

          &.checked {
            & > .checkbox { color: var(--ink-faint); }
            & > .task-text { color: var(--ink-faint); }
          }
        }

        /* Numbered items: Stickler works out their labels. */
        & li.numbered-item {
          & > .marker {
            color: var(--ink-soft);
          }
        }
      }

      /* A smart checklist's Done section. */
      & .done-header {
        font-size: 0.8em;
        font-weight: 700;
        letter-spacing: 0.06em;
        text-transform: uppercase;
        color: var(--ink-faint);
        margin: 1.2em 0 0.4em;
      }

      /* ------------------------------------------------ Quotes */

      & blockquote {
        margin: var(--block-space) 0;
        padding: 0 0 0 1em;
        border-left: 0.2em solid var(--rule);
        color: var(--ink-soft);

        & p:last-child { margin-bottom: 0; }

        /* A quote within a quote. */
        & blockquote { margin: var(--space) 0; }
      }

      /* ------------------------------------------------ Code blocks */

      & pre.code-block {
        font-size: 0.86em;
        line-height: 1.45;
        background: var(--code-background);
        padding: 0.8em 1em;
        border-radius: 0.4em;
        margin: var(--block-space) 0;

        /* Blocks marked with a language (```swift) have data-language="swift". */
        &[data-language] { }
      }

      /* ------------------------------------------------ Tables */

      & table.table {
        margin: var(--block-space) 0;
        font-size: 0.92em;
        line-height: 1.4;

        & th, & td {
          padding: 0.35em 0.75em 0.35em 0;
          text-align: left;
          vertical-align: top;
          border-bottom: 0.05em solid var(--rule);
        }

        & th {
          font-weight: 700;
          border-bottom: 0.1em solid var(--ink-soft);
        }

        & tr:last-child td { border-bottom: none; }
      }

      /* ------------------------------------------------ Images */

      & figure.image {
        margin: var(--block-space) 0;

        & img {
          border-radius: 0.2em;
        }
      }

      /* ------------------------------------------------ Rules and widgets */

      & hr {
        border: none;
        border-top: 0.05em solid var(--rule);
        margin: calc(var(--block-space) * 1.5) 0;
      }

      & .widget {
        margin: 0 0 var(--space);
        color: var(--ink-soft);

        & .label { }
        & .value { font-weight: 700; color: var(--ink); font-variant-numeric: tabular-nums; }

        /* :sum, with the total of the numbers it sees. */
        &.sum {
          & .label::before {
            /* content: "Σ "; */
          }
        }

        /* :count, with what it counts and how many. */
        &.count {
          & .unit { color: var(--ink); }
        }

        /* :toc, a list of links to the headings. */
        &.toc { }

        /* These do their work in the app, so Stickler hides them. To show one: */
        /* &.end { display: block; } */
      }
    }
    """#
}
