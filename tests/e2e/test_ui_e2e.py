"""End-to-end tests of ``dsd-measure ui`` in a real browser. No hand testing."""

import json
import re
import subprocess
import sys
import time

from playwright.sync_api import expect

DONE = "#progress-text:has-text('Measurement finished.')"


def wait_done(page, done=DONE, timeout=120000):
    """Wait for the end of a run. A run that ended with an error fails here at once, with what the page says."""
    page.wait_for_selector(f"{done}, p.error:not([hidden])", timeout=timeout)
    error = page.locator("p.error:not([hidden])")
    if error.count():
        raise AssertionError(f"the page shows: {error.first.inner_text()}\n{page.locator('#log').text_content()}")


def drop_file(page, name, data, zone="drop-a"):
    """A real drag-and-drop event carrying a File (not just setting the input)."""
    page.evaluate(
        """([name, bytes, zone]) => {
            const dt = new DataTransfer();
            dt.items.add(new File([new Uint8Array(bytes)], name));
            const z = document.getElementById(zone);
            z.dispatchEvent(new DragEvent('drop', {dataTransfer: dt, bubbles: true, cancelable: true}));
        }""", [name, list(data), zone])


def run_ui(page, converter_label, profile="quick"):
    page.get_by_role("radio", name=converter_label).check()
    page.get_by_label("Quick check" if profile == "quick" else "Full analysis").check()
    page.get_by_role("button", name="Run measurement").click()


def cli_metrics(tmp_path, only, adapter_lines):
    """The same suite through the CLI's own path (``dsd-measure run``), for comparison."""
    suite = tmp_path / "suite.toml"
    suite.write_text('[suite]\nprofile = "quick"\n\n[[device]]\n' + adapter_lines, encoding="utf-8")
    out = tmp_path / "cli-report"
    subprocess.run([sys.executable, "-m", "dsd_measure.cli", "run", str(suite), "-o", str(out), "--only", *only],
                   check=True, capture_output=True)
    (res,) = list(out.glob("*/results.json"))
    return json.loads(res.read_text(encoding="utf-8"))["metrics"], res.parent.parent


def ui_run_dirs(ui):
    return sorted((ui.data_dir / "runs").iterdir(), key=lambda p: p.stat().st_mtime)


def test_run_quick_and_figures_equal_cli(page, ui, tmp_path):
    run_ui(page, "Reference decoder (DSD to PCM)")
    wait_done(page)
    frame = page.frame_locator("#report")
    assert "measurement report" in frame.locator("h1").inner_text()
    assert "Measured with dsd-measure" in page.locator("#measured-with").inner_text()

    run_dir = ui_run_dirs(ui)[-1]
    (ui_res,) = list((run_dir / "report").glob("*/results.json"))
    ui_metrics = json.loads(ui_res.read_text(encoding="utf-8"))["metrics"]
    cli, _ = cli_metrics(tmp_path, ["tone_15k", "polarity"],
                         'name = "reference decoder"\nadapter = "reference"\nclass = "A"\nout_rate = 44100\n')
    assert ui_metrics == cli  # same engine, same numbers, bit for bit


def test_report_page_shows_cli_summary_values(page, ui, tmp_path):
    from dsd_measure.report import summary_pairs
    run_ui(page, "Reference decoder (DSD to PCM)")
    wait_done(page)
    run_dir = ui_run_dirs(ui)[-1]
    (res,) = list((run_dir / "report").glob("*/results.json"))
    pairs = summary_pairs(json.loads(res.read_text(encoding="utf-8"))["metrics"])
    assert pairs
    shown = page.frame_locator("#report").locator("body").inner_text()
    for label, value in pairs[:5]:
        assert str(value) in shown, (label, value)


def test_compare_two_runs_side_by_side(page_plots):
    page = page_plots
    for label in ("Reference decoder (DSD to PCM)", "Reference modulator (PCM to DSD)"):
        run_ui(page, label)
        wait_done(page)
        expect(page.locator("#run")).to_be_enabled()
    boxes = page.locator("#history input[type=checkbox]")
    expect(boxes).to_have_count(2)  # the history list loads just after the run ends
    assert page.get_by_role("button", name="Compare the two selected").is_disabled()
    boxes.nth(0).check()
    boxes.nth(1).check()
    page.get_by_role("button", name="Compare the two selected").click()
    table = page.locator("#compare-out table")
    table.wait_for()
    head = table.locator("th").all_inner_texts()
    assert any("decoder" in h for h in head) and any("modulator" in h for h in head)
    assert table.locator("tr").count() >= 3
    assert table.locator("td.v").count() >= 2  # a figure for each run
    imgs = page.locator("#compare-out img.overlay")
    expect(imgs.first).to_be_visible(timeout=60000)  # the overlay of both runs is drawn
    for _ in range(300):  # the first request draws the figures; the picture may still be loading
        if imgs.first.evaluate("i => i.complete && i.naturalWidth > 0"):
            break
        time.sleep(0.2)
    else:
        raise AssertionError("the overlay picture did not load")
    assert "Overlay of both runs" in imgs.first.get_attribute("alt")


def test_bad_input_is_refused_politely(page):
    page.get_by_role("tab", name="Compare two files").click()
    drop_file(page, "notes.txt", b"hello")
    page.wait_for_selector("#st-a:has-text('DSF or DFF')")
    drop_file(page, "fake.dsf", b"this is not a DSD file at all" * 10)
    page.wait_for_selector("#st-a:has-text('Not accepted')")
    assert page.locator("#go-files").is_disabled()  # nothing to analyse yet


def test_three_pages_keyboard_and_default(page):
    tabs = page.get_by_role("tab")
    assert tabs.all_inner_texts() == ["Compare converters / encoders", "Compare two files",
                                      "Analyse one file"]
    assert tabs.nth(0).get_attribute("aria-selected") == "true"
    assert page.locator("#page-files").is_hidden() and page.locator("#page-conv").is_visible()
    tabs.nth(0).focus()
    page.keyboard.press("ArrowRight")
    assert page.locator("#page-files").is_visible() and page.locator("#page-conv").is_hidden()
    page.keyboard.press("ArrowRight")
    assert page.locator("#page-one").is_visible()
    assert "properties of the file" in page.locator("#page-one .what").inner_text()


def test_compare_two_files_side_by_side(page, tone_dsfs):
    from dsd_measure.fileanalysis import analyse_file, summary_rows
    page.get_by_role("tab", name="Compare two files").click()
    for zone, key in (("drop-a", "loud"), ("drop-b", "quiet")):
        drop_file(page, f"{key}.dsf", tone_dsfs[key].read_bytes(), zone)
    page.wait_for_selector("#st-b:has-text('DSF, DSD64, 1 channel')")
    page.get_by_role("button", name="Compare the two files").click()
    wait_done(page, "#pb-files .ptext:has-text('Analysis finished.')", 180000)
    table = page.locator("#out-files table")
    table.wait_for()
    heads = table.locator("th").all_inner_texts()
    assert heads == ["Figure", "loud.dsf", "quiet.dsf"]
    # the figures on the page are the library's figures for the same files
    want = {r["label"]: r["value"] for r in summary_rows(analyse_file(tone_dsfs["loud"]))}
    row = table.locator("tr", has_text="Peak").first.locator("td").all_inner_texts()
    assert row[1] == want["Peak"] and row[1] != row[2]
    assert "-20.0" in row[1] and "-26.0" in row[2]
    assert table.locator("tr", has=page.locator("td", has_text="DR")).first.locator("td").nth(1).inner_text().startswith("0 (")
    assert page.locator("#out-files img.fileplot").get_attribute("src").endswith("spectrum.svg")
    note = page.locator("#out-files .note").inner_text()
    assert "properties of the files" in note and "Measured with dsd-measure" in note
    assert "inaudible" not in note.lower() and "transparent" not in note.lower()


def test_analyse_one_file_short_file_says_dr_not_measured(page, dsf_bytes):
    page.get_by_role("tab", name="Analyse one file").click()
    drop_file(page, "short.dsf", dsf_bytes, "drop-1")
    page.wait_for_selector("#st-1:has-text('DSF, DSD64, 2 channel')")
    page.get_by_role("button", name="Analyse the file").click()
    wait_done(page, "#pb-one .ptext:has-text('Analysis finished.')", 120000)
    page.locator("#out-one table").wait_for()
    assert "not measured" in page.locator("#out-one table").inner_text()


def test_analyse_one_file_known_tone(page, tone_dsfs):
    page.get_by_role("tab", name="Analyse one file").click()
    drop_file(page, "loud.dsf", tone_dsfs["loud"].read_bytes(), "drop-1")
    page.wait_for_selector("#st-1:has-text('1 channel')")
    page.get_by_role("button", name="Analyse the file").click()
    wait_done(page, "#pb-one .ptext:has-text('Analysis finished.')", 180000)
    page.locator("#out-one table").wait_for()
    text = page.locator("#out-one table").inner_text()
    assert "-20.0" in text and "-23.0" in text  # peak and RMS of a -20 dBFS sine, in dBFS


def test_cancel_a_running_measurement(browser, slow_ui):
    ctx = browser.new_context()
    page = ctx.new_page()
    page.goto(slow_ui.url)
    page.wait_for_selector("#converters input")
    run_ui(page, "Reference decoder (DSD to PCM)")
    page.wait_for_selector("#progress-text:has-text('Measuring')")
    assert page.locator("#run").is_disabled()
    t0 = time.time()
    page.get_by_role("button", name="Cancel").click()
    page.wait_for_selector("#progress-text:has-text('Cancelled.')", timeout=15000)
    assert time.time() - t0 < 15
    assert page.locator("#run").is_enabled()
    status = json.loads((sorted((slow_ui.data_dir / "runs").iterdir())[-1] / "status.json").read_text(encoding="utf-8"))
    assert status["status"] == "cancelled"
    ctx.close()


def test_keyboard_and_labels(page):
    page.keyboard.press("Tab")  # skip link
    assert page.evaluate("document.activeElement.className") == "skip"
    page.keyboard.press("Tab")
    assert page.evaluate("document.activeElement.id") == "tab-conv"
    for sel in ("#converters input", "input[name=profile]"):
        for i in range(page.locator(sel).count()):
            assert page.locator(sel).nth(i).evaluate("e => e.labels.length") == 1
    assert page.locator("iframe").get_attribute("title")


def test_phone_width_has_no_horizontal_scroll(browser, ui):
    ctx = browser.new_context(viewport={"width": 390, "height": 800})
    page = ctx.new_page()
    page.goto(ui.url)
    page.wait_for_selector("#converters input")
    assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
    ctx.close()


# ---- security, from the browser's point of view ---------------------------------------------
def test_no_token_no_access(browser, ui):
    ctx = browser.new_context()
    page = ctx.new_page()
    r = page.goto(ui.base + "/")
    assert r.status == 403
    r = page.goto(ui.base + "/?t=wrong")
    assert r.status == 403
    assert ctx.request.get(ui.base + "/api/runs").status == 403
    ctx.close()


def test_token_is_removed_from_the_address_bar(page):
    assert "t=" not in page.url


def test_cross_site_page_cannot_start_or_read(browser, ui, foreign):
    ctx = browser.new_context()
    page = ctx.new_page()
    page.goto(ui.url)  # the user is logged in to the UI in this browser
    before = len(ui_run_dirs(ui))
    foreign.html = f"""<script>
      window.result = {{}};
      fetch('{ui.base}/api/runs', {{method:'POST', credentials:'include', mode:'no-cors',
        headers:{{'Content-Type':'text/plain'}}, body: JSON.stringify({{profile:'quick', converter:'reference-decoder'}})}})
        .then(r => window.result.post = r.type, e => window.result.post = 'blocked');
      fetch('{ui.base}/api/runs', {{credentials:'include'}})
        .then(r => r.text().then(t => window.result.get = t), e => window.result.get = 'blocked');
      </script>"""
    other = ctx.new_page()
    other.goto(foreign.url)
    for _ in range(100):
        res = other.evaluate("window.result")
        if "get" in res and "post" in res:
            break
        time.sleep(0.1)
    assert res["get"] == "blocked"  # no CORS headers: the page cannot read anything
    time.sleep(1)
    assert len(ui_run_dirs(ui)) == before  # and the forged POST started nothing
    ctx.close()


def test_forged_post_with_cookie_but_no_csrf_header(page, ui):
    r = page.request.post(ui.base + "/api/runs", data=json.dumps({"profile": "quick", "converter": "reference-decoder"}))
    assert r.status == 403


def test_path_traversal_over_http(page, ui):
    for p in ("/report/%2e%2e/%2e%2e/etc/passwd", "/report/" + "0" * 32 + "/../../../etc/passwd",
              "/api/runs/..%2f..%2f", "/..%2f..%2fetc/passwd"):
        assert page.request.get(ui.base + p).status in (403, 404)


def test_non_local_bind_refused(tmp_path):
    r = subprocess.run([sys.executable, "-m", "dsd_measure.cli", "ui", "--host", "0.0.0.0", "--no-browser",
                        "--data-dir", str(tmp_path)], capture_output=True, text=True, timeout=30)
    assert r.returncode == 2 and "loopback" in r.stderr


# ---- G5: results you can keep, plain words, first-run help ---------------------------------
def fake_runs(ui, count, status="done", first=0):
    """Saved runs written straight into the data folder (the server reads the folder when asked)."""
    for i in range(first, first + count):
        rid = f"{i:032x}"
        d = ui.data_dir / "runs" / rid
        d.mkdir(parents=True)
        (d / "status.json").write_text(json.dumps({
            "id": rid, "status": status, "created": 1000 + i, "name": "", "converter": f"Old converter {i}",
            "converter_id": "x", "kind": "converter", "profile": "quick", "version": "0", "device": None}), encoding="utf-8")
    return [ui.data_dir / "runs" / f"{i:032x}" for i in range(first, first + count)]


def row_button(page, row, name):
    return page.locator("#history li").nth(row).get_by_role("button", name=re.compile(f"^{name}"))


def test_name_view_suite_run_again_and_delete(page):
    run_ui(page, "Reference decoder (DSD to PCM)")
    wait_done(page)
    expect(page.get_by_role("button", name="Open the report folder")).to_be_visible()
    page.locator("#history li").first.wait_for()
    page.get_by_label(re.compile("^Name for")).fill("before the update")
    row_button(page, 0, "Save name").click()
    expect(page.locator("#history li").first).to_contain_text("before the update")
    row_button(page, 0, "Suite file used").click()
    expect(page.locator("#suite-text")).to_contain_text("[suite]")
    expect(page.locator("#suite-title")).to_contain_text("read only")
    assert page.locator("#suite-text").evaluate("e => e.isContentEditable") is False
    row_button(page, 0, "Run again").click()
    wait_done(page)
    expect(page.locator("#history li")).to_have_count(2)
    expect(page.locator("#history li").nth(1)).to_contain_text("before the update")
    # the newest first; delete it, but only after being asked
    row_button(page, 0, "Delete").click()
    expect(page.locator("#ask")).to_be_visible()
    page.get_by_role("button", name="Keep it").click()
    expect(page.locator("#history li")).to_have_count(2)
    row_button(page, 0, "Delete").click()
    page.get_by_role("button", name="Delete it").click()
    expect(page.locator("#history li")).to_have_count(1)
    expect(page.locator("#history li").first).to_contain_text("before the update")


def test_full_saved_results_ask_before_anything_is_deleted(page, ui):
    dirs = fake_runs(ui, 10)
    page.reload()
    page.wait_for_selector("#converters input")
    page.select_option("#keep", "10")
    expect(page.locator("#keep-note")).to_contain_text("Nothing is deleted")
    run_ui(page, "Reference decoder (DSD to PCM)")
    expect(page.locator("#ask")).to_be_visible()
    text = page.locator("#ask-text").inner_text()
    assert "10 saved results" in text and "Old converter 0" in text and "Nothing has been deleted yet" in text
    assert page.evaluate("document.activeElement.textContent") == "Do not start"  # the safe answer has the focus
    page.get_by_role("button", name="Do not start").click()
    assert all(d.exists() for d in dirs)
    expect(page.locator("#run")).to_be_enabled()
    run_ui(page, "Reference decoder (DSD to PCM)")
    page.get_by_role("button", name="Delete it and start").click()
    wait_done(page)
    assert not dirs[0].exists() and dirs[1].exists()


def test_a_named_result_is_never_deleted_to_make_room(page, ui):
    dirs = fake_runs(ui, 11)  # ten unnamed (the limit) and one named
    st = json.loads((dirs[0] / "status.json").read_text(encoding="utf-8"))
    st["name"] = "keep me"
    (dirs[0] / "status.json").write_text(json.dumps(st), encoding="utf-8")
    page.reload()
    page.wait_for_selector("#converters input")
    page.select_option("#keep", "10")
    run_ui(page, "Reference decoder (DSD to PCM)")
    page.wait_for_selector("#ask:not([hidden])")
    assert "Old converter 1" in page.locator("#ask-text").inner_text()  # the oldest unnamed one, not "keep me"
    page.get_by_role("button", name="Keep up to 25 results, then start").click()
    wait_done(page)
    assert all(d.exists() for d in dirs)


def test_a_failed_result_is_listed_in_words_and_can_be_deleted(page, ui):
    (d,) = fake_runs(ui, 1, status="failed")
    page.reload()
    page.wait_for_selector("#converters input")
    row = page.locator("#history li").first
    expect(row).to_contain_text("did not finish")
    assert row.get_by_role("checkbox").is_disabled()
    row_button(page, 0, "Delete").click()
    page.get_by_role("button", name="Delete it").click()
    expect(page.locator("#history li")).to_have_count(0)
    assert not d.exists()
    expect(page.locator("#hist-empty")).to_be_visible()


def test_first_run_text_is_shown_once_and_can_be_shown_again(page, ui):
    intro = page.locator("#intro")
    expect(intro).to_be_visible()
    assert "does not say which converter sounds better" in intro.inner_text()
    page.get_by_role("button", name="Got it").click()
    expect(intro).to_be_hidden()
    page.reload()
    page.wait_for_selector("#converters input")
    expect(intro).to_be_hidden()
    page.get_by_role("button", name="Show the introduction again").click()
    expect(intro).to_be_visible()


def test_time_is_said_in_words(page):
    assert "few minutes" in page.locator("#time-words").inner_text()
    page.get_by_label("Full analysis").check()
    assert "hour" in page.locator("#time-words").inner_text()


def test_progress_is_in_plain_words(browser, slow_ui):
    ctx = browser.new_context()
    page = ctx.new_page()
    page.goto(slow_ui.url)
    page.wait_for_selector("#converters input")
    run_ui(page, "Reference decoder (DSD to PCM)")
    page.wait_for_selector("#progress-text:has-text('Test 1 of up to')")
    text = page.locator("#progress-text").inner_text()
    assert "Measuring Reference decoder" in text and "_" not in text
    page.get_by_role("button", name="Cancel").click()
    page.wait_for_selector("#progress-text:has-text('Cancelled.')", timeout=15000)
    ctx.close()
