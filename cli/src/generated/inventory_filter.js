(function() {
	// src/inventory/filter.ts
	/**
	* The inventory's client script: the search box and the fold controls.
	*
	* This is the first part of the exported document to be authored in the
	* frontend stack rather than written by hand — see `docs/FRONTEND-CONTRACT.md`,
	* *The target state*. Vite bundles it at build time into
	* `cli/src/generated/inventory_filter.js`, which the Rust binary compiles in
	* with `include_str!` exactly as it compiled in the hand-written file before
	* it. Nothing here runs in the desktop window: it runs in whatever browser
	* opens `TLHdig_Beta_0.3.html`, which may be offline and is certainly not
	* running Node.
	*
	* The document works without it. Without this script the table is a plain,
	* fully expanded list, the search box swallows what is typed, and the fold
	* button folds nothing — which is why the controls are only admitted to the
	* page (`filter-on`) once this has run.
	*/
	/**
	* The cell that carries the row's position in the table rather than its data.
	*
	* Asked for by the class the crate puts on it, not by its index. The order of
	* the columns is declared once, in `cli/src/html.rs`, and an index written here
	* was a second copy of that order with nothing holding the two together: a
	* column inserted before this one would have sent the search quietly looking at
	* the wrong cell.
	*/
	var ROW_NUMBER_CELL = ".num";
	var COLLAPSE = "Collapse fragments";
	var EXPAND = "Expand fragments";
	/**
	* Text as the search compares it: lower case, and without the marks letters
	* carry – `Ḫattušili` reads as `hattusili`, and so does what a reader types.
	*
	* One function for the index and the query, applied once to each: to every
	* row and heading when the index is built, and to the query on each input,
	* never to the rows again. Decomposing (NFD) and dropping every combining mark
	* (`\p{M}`) takes the marks off every accented letter of the corpus and of the
	* catalogue's titles – Ḫ, š, ā, ī, ū, É, Ú, ğ, İ, Ṭ and the rest – and makes a
	* composed and a decomposed spelling the same text. Nothing is transliterated:
	* `ä` becomes `a`, never `ae`. What has no mark to drop – dashes, quotation
	* marks, the subscript `₄` – stays as it is (found 2026-10-04, owner's
	* decision of that day).
	*/
	function fold(text) {
		return text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
	}
	/**
	* The text a manuscript row is searched by: what it says, not where it sits.
	*
	* The row's own `textContent` was used here, and it begins with the ordinal in
	* the first cell — so `12345` matched row 12 345, whose fields contain no such
	* number, and any four-digit year also reached the rows numbered after it. The
	* ordinal is typography: it renumbers itself whenever the corpus grows, and
	* nothing in the archive answers to it.
	*
	* Cells are joined with a newline rather than a space, so a query cannot run
	* from the end of one column into the start of the next.
	*
	* The other spellings of an editor are in the text already: the crate writes
	* them into the row after the visible name, out of sight, and `textContent`
	* reads a hidden element like any other. Which spellings name one and the same
	* person is a fact about the corpus, and it was stated here until 2026-09-06 —
	* see `presentation::EDITOR_ALIASES`, where the crate that renders the cell now
	* says it once.
	*/
	function rowText(tr) {
		const parts = [];
		for (const cell of tr.cells) {
			var _cell$textContent;
			if (cell.matches(ROW_NUMBER_CELL)) continue;
			parts.push((_cell$textContent = cell.textContent) !== null && _cell$textContent !== void 0 ? _cell$textContent : "");
		}
		return fold(parts.join("\n"));
	}
	/**
	* The text a heading is searched by: the catalogue number it names, and the
	* title the catalogue gives that number.
	*
	* Its `textContent` also carries the tally beside the label, with nothing in
	* between — the heading of `CTH 1` with six manuscripts reads `CTH 16`. A
	* search for `CTH 16` therefore opened `CTH 1` and counted all six of its
	* manuscripts as matches, and `CTH 316` did the same to `CTH 3`. So the tally
	* is left out, and the number and the title are read on their own.
	*
	* The title was left out with it until 2026-10-04, and a reader looking for a
	* text by name – `Tunnawiya`, `Ḫattušili` – found nothing. It is read as text:
	* a superscript such as `<sup>LÚ</sup>` is its letters, as on the screen.
	* Unicode indices also take their keyboard spelling. Newlines keep a query
	* from running from the number into the title.
	*/
	function groupText(tr) {
		var _tr$textContent, _label$textContent, _tr$querySelector;
		const label = tr.querySelector(".group-label");
		if (!label) return fold((_tr$textContent = tr.textContent) !== null && _tr$textContent !== void 0 ? _tr$textContent : "");
		const parts = [(_label$textContent = label.textContent) !== null && _label$textContent !== void 0 ? _label$textContent : ""];
		const title = (_tr$querySelector = tr.querySelector(".group-title")) === null || _tr$querySelector === void 0 ? void 0 : _tr$querySelector.textContent;
		if (title) {
			parts.push(title);
			const keyboardSpelling = title.replace(/[ᵃ₀-₉]/g, (index) => index.normalize("NFKD"));
			if (keyboardSpelling !== title) parts.push(keyboardSpelling);
		}
		return fold(parts.join("\n"));
	}
	function setFolded(group, folded) {
		group.folded = folded;
		const columns = group.table.tHead;
		if (columns) columns.hidden = folded;
		group.tr.classList.toggle("folded", folded);
		const button = group.tr.querySelector(".group-toggle");
		if (button) button.setAttribute("aria-expanded", folded ? "false" : "true");
	}
	/**
	* A count as the rest of this English inventory writes numbers.
	*
	* The locale is named rather than left to the reader's machine: with none,
	* the same page said "Match: 1,234" on one machine and "Match: 1.234" or
	* "Match: 1 234" on the next. Fixed 2026-09-22 at the owner's word.
	*/
	function count(n) {
		return n.toLocaleString("en-US");
	}
	/**
	* Wire the search box and the fold controls to the table.
	*
	* Does nothing at all if the document holds no search box or no table, which
	* is what the CLI writes when there is nothing to inventory.
	*/
	function attachInventoryFilter(doc) {
		const input = doc.getElementById("q");
		const inventory = doc.getElementById("inv");
		const hint = doc.getElementById("hint");
		const foldAll = doc.getElementById("fold-all");
		if (!input || !inventory) return;
		doc.body.classList.add("filter-on");
		const groups = [];
		for (const table of inventory.querySelectorAll("table")) {
			const rows = Array.from(table.querySelectorAll("tbody > tr:not(.print-columns)"));
			const heading = rows.shift();
			if (!heading) continue;
			groups.push({
				table,
				tr: heading,
				text: groupText(heading),
				items: rows,
				texts: rows.map(rowText),
				folded: false
			});
		}
		/** The toolbar button folds everything, or opens everything back up. */
		function syncFoldAll() {
			if (!foldAll) return;
			const anyOpen = groups.some((group) => !group.folded);
			foldAll.textContent = anyOpen ? COLLAPSE : EXPAND;
			foldAll.setAttribute("aria-expanded", anyOpen ? "true" : "false");
		}
		/** Apply the current query and fold state to every row. */
		function render() {
			var _inventory$querySelec;
			const q = fold((input.value || "").trim());
			let firstVisible;
			let matches = 0;
			let onScreen = 0;
			for (const group of groups) {
				const labelHit = q !== "" && group.text.includes(q);
				let anyHit = labelHit;
				const hits = [];
				for (let i = 0; i < group.items.length; i++) {
					const hit = q === "" || labelHit || group.texts[i].includes(q);
					hits.push(hit);
					if (hit) anyHit = true;
				}
				const groupVisible = q === "" || anyHit;
				group.table.hidden = !groupVisible;
				if (groupVisible && !firstVisible) firstVisible = group.table;
				for (let j = 0; j < group.items.length; j++) {
					const show = groupVisible && hits[j];
					group.items[j].hidden = !show || group.folded;
					if (show) {
						matches++;
						if (!group.folded) onScreen++;
					}
				}
			}
			inventory === null || inventory === void 0 || (_inventory$querySelec = inventory.querySelector("[data-screen-columns]")) === null || _inventory$querySelec === void 0 || _inventory$querySelec.removeAttribute("data-screen-columns");
			if (onScreen > 0) firstVisible === null || firstVisible === void 0 || firstVisible.setAttribute("data-screen-columns", "");
			if (hint) {
				if (q === "") hint.textContent = "";
				else if (!matches) hint.textContent = "No matches";
				else if (onScreen === matches) hint.textContent = "Match: " + count(matches);
				else hint.textContent = "Match: " + count(matches) + " · " + count(onScreen) + " shown";
			}
			syncFoldAll();
		}
		input.addEventListener("input", render);
		if (foldAll) foldAll.addEventListener("click", () => {
			const fold = foldAll.textContent === COLLAPSE;
			for (const group of groups) setFolded(group, fold);
			render();
		});
		inventory.addEventListener("click", (event) => {
			const target = event.target;
			const button = target && target.closest ? target.closest(".group-toggle") : null;
			if (!button) return;
			const row = button.closest("tr");
			for (const group of groups) if (group.tr === row) {
				setFolded(group, !group.folded);
				render();
				return;
			}
		});
		render();
	}
	// src/inventory/main.ts
	/**
	* The entry Vite bundles into the exported inventory.
	*
	* One line, on purpose: everything the script does is in `filter.ts`, where a
	* test can drive it against a document it built itself. This file is the only
	* part that assumes it is running in the page.
	*/
	attachInventoryFilter(document);
})();
