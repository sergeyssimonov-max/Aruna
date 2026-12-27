(function() {
	// src/search-text.ts
	function fold(text) {
		if (!/[\u0080-\uffff]/.test(text)) return text.toLowerCase();
		return text.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");
	}
	function searchQuery(input) {
		return fold(input.trim());
	}
	function searchHeading(label, title) {
		const keyboard = title.replace(/[ᵃ₀-₉]/g, (index) => index.normalize("NFKD"));
		return fold((keyboard === title ? [label, title] : [
			label,
			title,
			keyboard
		]).join("\n"));
	}
	// src/inventory/filter.ts
	function rowText(row) {
		const fields = [];
		for (const cell of row.cells) {
			var _cell$textContent;
			if (!cell.matches(".num")) fields.push((_cell$textContent = cell.textContent) !== null && _cell$textContent !== void 0 ? _cell$textContent : "");
		}
		return fold(fields.join("\n"));
	}
	function indexGroups(inventory) {
		const groups = [];
		for (const table of inventory.querySelectorAll("table")) {
			var _heading$querySelecto, _heading$querySelecto2, _label$textContent, _heading$textContent;
			const rows = Array.from(table.querySelectorAll("tbody > tr:not(.print-columns)"));
			const heading = rows.shift();
			if (!heading) continue;
			const label = heading.querySelector(".group-label");
			const title = (_heading$querySelecto = (_heading$querySelecto2 = heading.querySelector(".group-title")) === null || _heading$querySelecto2 === void 0 ? void 0 : _heading$querySelecto2.textContent) !== null && _heading$querySelecto !== void 0 ? _heading$querySelecto : "";
			groups.push({
				table,
				heading,
				title: label ? searchHeading((_label$textContent = label.textContent) !== null && _label$textContent !== void 0 ? _label$textContent : "", title) : fold((_heading$textContent = heading.textContent) !== null && _heading$textContent !== void 0 ? _heading$textContent : ""),
				rows,
				texts: rows.map(rowText),
				folded: false,
				matches: rows.length
			});
		}
		return groups;
	}
	function filterGroup(group, query) {
		const hits = !query || group.title.includes(query) ? null : group.texts.map((text) => text.includes(query));
		if (hits && !hits.includes(true)) {
			group.matches = 0;
			if (!group.table.hidden) group.table.hidden = true;
			return;
		}
		let matches = 0;
		for (let i = 0; i < group.rows.length; i++) {
			const row = group.rows[i];
			const hit = !hits || hits[i];
			const hidden = group.folded || !hit;
			if (row.hidden !== hidden) row.hidden = hidden;
			if (hit) matches++;
		}
		group.matches = matches;
		if (group.table.hidden) group.table.hidden = false;
	}
	function setFolded(group, folded, query) {
		var _group$heading$queryS;
		if (group.folded === folded) return;
		group.folded = folded;
		if (group.table.tHead) group.table.tHead.hidden = folded;
		group.heading.classList.toggle("folded", folded);
		(_group$heading$queryS = group.heading.querySelector(".group-toggle")) === null || _group$heading$queryS === void 0 || _group$heading$queryS.setAttribute("aria-expanded", String(!folded));
		if (group.matches) filterGroup(group, query);
	}
	function searchHint(query, matches, shown) {
		if (!query) return "";
		if (!matches) return "No matches";
		const total = "Match: " + matches.toLocaleString("en-US");
		return shown === matches ? total : total + " · " + shown.toLocaleString("en-US") + " shown";
	}
	function attachInventoryFilter(doc) {
		const input = doc.querySelector("#q");
		const inventory = doc.getElementById("inv");
		if (!input || !inventory) return;
		const groups = indexGroups(inventory);
		const hint = doc.getElementById("hint");
		const foldAll = doc.getElementById("fold-all");
		let query = "";
		let columnTable;
		const anyOpen = () => groups.some((group) => !group.folded);
		function syncControls() {
			let matches = 0;
			let shown = 0;
			let first;
			for (const group of groups) {
				var _first;
				if (!group.matches) continue;
				(_first = first) !== null && _first !== void 0 || (first = group.table);
				matches += group.matches;
				if (!group.folded) shown += group.matches;
			}
			const columns = shown ? first : void 0;
			if (columns !== columnTable) {
				columnTable === null || columnTable === void 0 || columnTable.removeAttribute("data-screen-columns");
				columns === null || columns === void 0 || columns.setAttribute("data-screen-columns", "");
				columnTable = columns;
			}
			if (hint) hint.textContent = searchHint(query, matches, shown);
			if (foldAll) {
				const open = anyOpen();
				foldAll.textContent = open ? "Collapse fragments" : "Expand fragments";
				foldAll.setAttribute("aria-expanded", String(open));
			}
		}
		function search(value) {
			const next = searchQuery(value);
			if (next !== query) {
				query = next;
				for (const group of groups) filterGroup(group, query);
			}
			syncControls();
		}
		input.addEventListener("input", () => search(input.value));
		foldAll === null || foldAll === void 0 || foldAll.addEventListener("click", () => {
			const collapse = anyOpen();
			for (const group of groups) setFolded(group, collapse, query);
			syncControls();
		});
		inventory.addEventListener("click", (event) => {
			var _event$target$closest;
			if (!(event.target instanceof Element)) return;
			const heading = (_event$target$closest = event.target.closest(".group-toggle")) === null || _event$target$closest === void 0 ? void 0 : _event$target$closest.closest("tr");
			if (!heading) return;
			const group = groups.find((candidate) => candidate.heading === heading);
			if (!group) return;
			setFolded(group, !group.folded, query);
			syncControls();
		});
		search(input.value);
		doc.body.classList.add("filter-on");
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
