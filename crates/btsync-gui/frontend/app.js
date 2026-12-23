const { invoke } = window.__TAURI__.core;

const $ = (id) => document.getElementById(id);

let currentReport = null;
let selectedSource = null;

async function doScan() {
  setStatus("scanning", "⟳", "Scanning…");
  $("rescan-btn").disabled = true;
  try {
    const report = await invoke("scan");
    currentReport = report;
    if (!report.error && !report.installs.some((i) => i.label === selectedSource)) {
      const live = report.installs.find((i) => i.path === "/");
      selectedSource = live
        ? live.label
        : report.installs.length
          ? report.installs[0].label
          : null;
    }
    render(report);
  } catch (e) {
    setStatus("error", "✕", `Scan failed: ${e}`);
  } finally {
    $("rescan-btn").disabled = false;
  }
}

function render(report) {
  if (report.error) {
    setStatus("error", "✕", report.error);
    return;
  }

  const installs = report.installs;
  if (installs.length === 0) {
    $("source-body").innerHTML = `<span class="muted">No OS detected</span>`;
    $("targets-body").innerHTML = `<span class="muted">No OS detected</span>`;
    setStatus("empty", "—", "No OS installs detected under /proc/mounts");
    return;
  }

  renderSourcePicker(installs);
  renderTargets(installs);

  const diverged = report.diverged_count;
  const detailsToggle = $("details-toggle");

  if (diverged === 0) {
    const total = report.devices.length;
    setStatus(
      "synced",
      "✓",
      `${total} device${plural(total)} in sync across ${installs.length} OS${installs.length === 1 ? "" : "es"}`,
    );
    $("sync-icon").textContent = "✓";
    $("sync-btn").disabled = true;
    $("sync-btn").title = "Nothing to sync";
  } else {
    setStatus(
      "warn",
      "⚠",
      `${diverged} device${plural(diverged)} need${diverged === 1 ? "s" : ""} syncing`,
    );
    $("sync-icon").textContent = "⟳";
    updateSyncButton();
  }

  detailsToggle.hidden = report.devices.length === 0;
  renderDetails(report);
}

function renderSourcePicker(installs) {
  const source = installs.find((i) => i.label === selectedSource) || installs[0];
  selectedSource = source.label;

  if (installs.length === 1) {
    $("source-body").innerHTML =
      `<strong>${esc(source.label)}</strong>` +
      `<span class="muted" style="font-size:11px">${esc(source.device_count)} device${plural(source.device_count)}</span>`;
    return;
  }

  const options = installs
    .map(
      (i) =>
        `<option value="${esc(i.label)}" ${i.label === selectedSource ? "selected" : ""}>${esc(i.label)}</option>`,
    )
    .join("");
  $("source-body").innerHTML =
    `<select id="source-select">${options}</select>` +
    `<span class="muted" style="font-size:11px">${esc(source.device_count)} device${plural(source.device_count)}</span>`;
  $("source-select").addEventListener("change", (e) => {
    selectedSource = e.target.value;
    renderSourcePicker(currentReport.installs);
    renderTargets(currentReport.installs);
  });
}

function renderTargets(installs) {
  const targets = installs.filter((i) => i.label !== selectedSource);
  if (targets.length === 0) {
    $("targets-body").innerHTML = `<span class="muted">No other OS detected</span>`;
  } else {
    $("targets-body").innerHTML = targets
      .map((t) => `<strong>${esc(t.label)}</strong>`)
      .join("");
  }
}

function checkedMacs() {
  return [...document.querySelectorAll("#details input[data-mac]:checked")].map(
    (cb) => cb.dataset.mac,
  );
}

function updateSyncButton() {
  if (!currentReport || currentReport.diverged_count === 0) return;
  const n = checkedMacs().length;
  const btn = $("sync-btn");
  btn.disabled = n === 0;
  btn.title = n === 0 ? "No devices selected" : `Sync ${n} device${plural(n)}`;
}

function renderDetails(report) {
  const el = $("details");
  if (report.devices.length === 0) {
    el.innerHTML = `<p class="muted" style="padding:14px">No devices found on any OS.</p>`;
    return;
  }
  const rows = report.devices
    .map((d) => {
      const perSrc = d.per_source
        .map(
          (ps) =>
            `<span class="per-src ${ps.present ? "present" : "absent"}">` +
              `${esc(ps.label)} <span class="dot">${ps.present ? "●" : "○"}</span>` +
            `</span>`,
        )
        .join("");
      const name = d.name ? ` <span class="dev-name">— ${esc(d.name)}</span>` : "";
      const checkbox =
        d.status === "diverged"
          ? `<input type="checkbox" data-mac="${esc(d.device)}" checked>`
          : `<input type="checkbox" disabled>`;
      return `
        <div class="device-row ${d.status}">
          <div class="dev-main">
            ${checkbox}
            <span class="dev-mac">${esc(d.device)}</span>${name}
            <span class="dev-status">${statusLabel(d)}</span>
          </div>
          <div class="dev-sources">${perSrc}</div>
        </div>
      `;
    })
    .join("");
  el.innerHTML = rows;
  el.querySelectorAll("input[data-mac]").forEach((cb) =>
    cb.addEventListener("change", updateSyncButton),
  );
}

async function openPreview() {
  const btn = $("sync-btn");
  btn.disabled = true;
  try {
    const preview = await invoke("plan_sync", {
      source: selectedSource,
      only: checkedMacs(),
    });
    renderPreview(preview);
  } catch (e) {
    renderModalError(`Could not build sync plan: ${e}`);
  } finally {
    updateSyncButton();
  }
}

function renderPreview(preview) {
  const warnings = preview.warnings
    .map((w) => `<p class="modal-warning">⚠ ${esc(w)}</p>`)
    .join("");

  if (preview.entries.length === 0) {
    $("modal-title").textContent = "Nothing to sync";
    $("modal-body").innerHTML =
      warnings + `<p class="muted">All selected devices are already in sync.</p>`;
    showModal({ confirm: false });
    return;
  }

  const rows = preview.entries
    .map(
      (e) => `
      <div class="plan-entry">
        <div class="plan-main">
          <span class="dev-mac">${esc(e.device)}</span>
          ${e.name ? `<span class="dev-name">— ${esc(e.name)}</span>` : ""}
          <span class="plan-route">${esc(e.source)} → <strong>${esc(e.target)}</strong></span>
        </div>
        <div class="plan-meta">
          <span>${esc(e.keys)}</span>
          <span class="muted">backup: ${esc(e.planned_backup)}</span>
        </div>
      </div>
    `,
    )
    .join("");

  const n = preview.entries.length;
  $("modal-title").textContent = "Sync preview — no changes written yet";
  $("modal-body").innerHTML =
    warnings +
    rows +
    `<p class="muted" style="font-size:12px">Each target is backed up before being overwritten.</p>`;
  $("modal-confirm").textContent = `Sync ${n} ${n === 1 ? "entry" : "entries"}`;
  showModal({ confirm: true });
}

async function doApply() {
  const confirmBtn = $("modal-confirm");
  confirmBtn.disabled = true;
  confirmBtn.textContent = "Syncing…";
  try {
    const results = await invoke("apply_sync", {
      source: selectedSource,
      only: checkedMacs(),
    });
    renderResults(results);
  } catch (e) {
    renderModalError(`Sync failed: ${e}`);
  } finally {
    confirmBtn.disabled = false;
  }
}

function renderResults(results) {
  const failed = results.filter((r) => r.result === "failed").length;
  $("modal-title").textContent = failed
    ? `Sync finished with ${failed} failure${plural(failed)}`
    : "Sync complete";

  const rows = results
    .map((r) => {
      const icon =
        r.result === "written" ? "✓" : r.result === "unchanged" ? "=" : "✕";
      const detail =
        r.result === "written"
          ? `backup: ${esc(r.detail)}`
          : r.result === "unchanged"
            ? "already matched"
            : esc(r.detail);
      return `
        <div class="plan-entry result-${esc(r.result)}">
          <div class="plan-main">
            <span class="result-icon">${icon}</span>
            <span class="dev-mac">${esc(r.device)}</span>
            ${r.name ? `<span class="dev-name">— ${esc(r.name)}</span>` : ""}
            <span class="plan-route">→ <strong>${esc(r.target)}</strong></span>
          </div>
          <div class="plan-meta"><span class="muted">${detail}</span></div>
        </div>
      `;
    })
    .join("");

  $("modal-body").innerHTML =
    rows || `<p class="muted">Nothing needed syncing.</p>`;
  showModal({ confirm: false, closeLabel: "Close" });
}

function renderModalError(message) {
  $("modal-title").textContent = "Error";
  $("modal-body").innerHTML = `<p class="modal-error">${esc(message)}</p>`;
  showModal({ confirm: false });
}

function showModal({ confirm, closeLabel = "Cancel" }) {
  $("modal-confirm").hidden = !confirm;
  $("modal-cancel").textContent = closeLabel;
  $("modal").hidden = false;
}

function closeModal() {
  const wasResult = $("modal-cancel").textContent === "Close";
  $("modal").hidden = true;
  if (wasResult) doScan();
}

function statusLabel(d) {
  if (d.status === "in_sync") return "in sync";
  if (d.status === "orphan") return "only on one OS";
  return `diverged (newest: ${esc(d.newest || "?")})`;
}

function setStatus(cls, icon, text) {
  const el = $("status");
  el.className = "status " + cls;
  $("status-icon").textContent = icon;
  $("status-text").textContent = text;
}

function plural(n, suffix = "s") {
  return n === 1 ? "" : suffix;
}

function esc(s) {
  return String(s).replace(/[&<>"']/g, (c) => ({
    "&": "&amp;",
    "<": "&lt;",
    ">": "&gt;",
    '"': "&quot;",
    "'": "&#39;",
  })[c]);
}

$("details-toggle").addEventListener("click", () => {
  const d = $("details");
  d.hidden = !d.hidden;
  $("details-toggle").textContent = d.hidden ? "Details ▾" : "Details ▴";
});

$("rescan-btn").addEventListener("click", doScan);
$("sync-btn").addEventListener("click", openPreview);
$("modal-cancel").addEventListener("click", closeModal);
$("modal-confirm").addEventListener("click", doApply);

doScan();
