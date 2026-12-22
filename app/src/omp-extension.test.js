import { expect, test } from "vitest";
import { readForm } from "../../omp-extension/index.js";

test("one pick-one question becomes clickable options", () => {
	const form = readForm(`<form><p>Sessions are lost on restart.</p><fieldset><legend>Session store</legend>
		<label><input type="radio" name="store" value="sqlite" checked> SQLite: one file &amp; no service</label>
		<label><input value="redis" name="store" type="radio"> <b>Redis</b></label></fieldset></form>`);
	expect(form.question).toBe("Session store");
	expect(form.options).toEqual(["SQLite: one file & no service", "Redis"]);
	expect(form.text).toBe("Sessions are lost on restart.");
});

test("a form that needs more than one answer only offers the text", () => {
	const form = readForm(`<form><fieldset><legend>Store</legend>
		<label><input type="radio" name="store" value="a"> A</label>
		<label><input type="radio" name="store" value="b"> B</label></fieldset>
		<label>Days <input type="number" name="days" value="30"></label></form>`);
	expect(form.options).toEqual([]);
	expect(form.text).toContain("• A\n• B\nDays");
});

test("odd forms never throw", () => {
	for (const html of ["", "<form>", "&#99999999999; &bogus; <label>", "<label><input type=radio name=x></label>"]) {
		expect(typeof readForm(html).text).toBe("string");
	}
});
