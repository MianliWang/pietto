"use strict";

// A classic local script also works when the reader opens index.html via file://.
const base = new URL(".", document.currentScript.src);
const find = document.querySelector("#_find");
const dialog = document.querySelector("dialog");
const input = dialog.querySelector("input[type=search]");
const archives = dialog.querySelector("input[type=checkbox]");
const results = dialog.querySelector("#_results");
const statusLine = dialog.querySelector("[role=status]");
const menu = document.querySelector(".menu");
const contents = document.querySelector(".toc");
const narrow = matchMedia("(max-width: 860px)");
const compact = matchMedia("(max-width: 1160px)");

function resize() {
    menu.open = !narrow.matches;
    contents.open = !compact.matches;
}
narrow.addEventListener("change", resize);
compact.addEventListener("change", resize);
resize();
contents.addEventListener("click", event => {
    if (compact.matches && event.target.closest("a")) contents.open = false;
});

function search() {
    const terms = input.value.toLowerCase().trim().split(/\s+/).filter(Boolean);
    results.replaceChildren();
    if (!terms.length) {
        statusLine.textContent = "Enter a heading, keyword or diagnostic code.";
        return;
    }
    if (!window.piettoSearch) return;
    const matches = [];
    for (const [history, path, title, section, text] of window.piettoSearch) {
        if (history && !archives.checked) continue;
        const heading = section.toLowerCase();
        const body = text.toLowerCase();
        if (!terms.every(term => heading.includes(term) || body.includes(term))) continue;
        const score = terms.filter(term => heading.includes(term)).length;
        const start = Math.max(0, body.indexOf(terms[0]) - 42);
        const excerpt = (start ? "…" : "") + text.slice(start, start + 165);
        matches.push({history, path, title, section, score, excerpt});
    }
    matches.sort((a, b) => b.score - a.score || Number(a.history) - Number(b.history));
    statusLine.textContent = matches.length ? "Matching sections · " + matches.length
        + (matches.length > 40 ? " (first 40 shown)" : "") : "No matches. Try fewer words.";
    for (const match of matches.slice(0, 40)) {
        const link = document.createElement("a");
        link.href = new URL(match.path, base);
        const title = document.createElement("small");
        title.textContent = (match.history ? "History · " : "") + match.title;
        const section = document.createElement("strong");
        section.textContent = match.section;
        const excerpt = document.createElement("span");
        excerpt.textContent = match.excerpt;
        link.append(title, section, excerpt);
        results.append(link);
    }
    results.scrollTop = 0;
}

let pending;
input.addEventListener("input", () => {
    clearTimeout(pending);
    pending = setTimeout(search, 100);
});
archives.addEventListener("change", search);
results.addEventListener("click", () => dialog.close());
input.addEventListener("keydown", event => {
    if (event.key === "Enter") {
        search();
        results.querySelector("a")?.click();
    }
    if (event.key === "ArrowDown") {
        event.preventDefault();
        results.querySelector("a")?.focus();
    }
});
find.addEventListener("click", () => {
    dialog.showModal();
    input.select();
    if (window.piettoSearch) return search();
    statusLine.textContent = "Opening local index…";
    const script = document.createElement("script");
    script.src = new URL("search.js", base);
    script.onload = search;
    script.onerror = () => {
        statusLine.textContent = "Cannot open search.js. Keep the entire site directory together.";
    };
    document.head.append(script);
});
document.querySelector("#_close").addEventListener("click", () => dialog.close());
document.addEventListener("keydown", event => {
    if (!dialog.open && !event.altKey && !event.ctrlKey && !event.metaKey && event.key === "/") {
        event.preventDefault();
        find.click();
    }
});
