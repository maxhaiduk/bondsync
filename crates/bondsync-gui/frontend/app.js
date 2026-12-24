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
    $("toolbar").hidden = true;
    $("devices").innerHTML = "";
    updateSyncButton();
    return;
  }

  const installs = report.installs;
  if (installs.length === 0) {
    setStatus("empty", "—", "No OS installs detected under /proc/mounts");
    $("toolbar").hidden = true;
    $("devices").innerHTML = "";
    updateSyncButton();
    return;
  }

  renderToolbar(installs);
  renderDevices(report);
  updateSyncButton();

  const diverged = report.diverged_count;
  if (diverged === 0) {
    const total = report.devices.length;
    setStatus(
      "synced",
      "✓",
      `${total} device${plural(total)} in sync across ${installs.length} OS${installs.length === 1 ? "" : "es"}`,
    );
  } else {
    setStatus(
      "warn",
      "⚠",
      `${diverged} device${plural(diverged)} need${diverged === 1 ? "s" : ""} syncing`,
    );
  }
}

function renderToolbar(installs) {
  $("toolbar").hidden = false;
  const source = installs.find((i) => i.label === selectedSource) || installs[0];
  selectedSource = source.label;

  if (installs.length === 1) {
    $("source-body").innerHTML = `<strong>${esc(source.label)}</strong>`;
  } else {
    const options = installs
      .map(
        (i) =>
          `<option value="${esc(i.label)}" ${i.label === selectedSource ? "selected" : ""}>${esc(i.label)}</option>`,
      )
      .join("");
    $("source-body").innerHTML = `<select id="source-select">${options}</select>`;
    $("source-select").addEventListener("change", (e) => {
      selectedSource = e.target.value;
      renderToolbar(currentReport.installs);
    });
  }

  const targets = installs.filter((i) => i.label !== selectedSource);
  $("targets-body").innerHTML = targets.length
    ? `→ writes to: <strong>${targets.map((t) => esc(t.label)).join(", ")}</strong>`
    : `<span class="muted">no other OS detected</span>`;
}

function checkedMacs() {
  return [...document.querySelectorAll("#devices input[data-mac]:checked")].map(
    (cb) => cb.dataset.mac,
  );
}

function updateSyncButton() {
  const btn = $("sync-btn");
  if (!currentReport || currentReport.error || currentReport.diverged_count === 0) {
    btn.disabled = true;
    btn.textContent = "Nothing to sync";
    return;
  }
  const n = checkedMacs().length;
  btn.disabled = n === 0;
  btn.textContent =
    n === 0 ? "No devices selected" : `Sync ${n} device${plural(n)}`;
}

function renderDevices(report) {
  const el = $("devices");
  if (report.devices.length === 0) {
    el.innerHTML = `<p class="muted" style="padding:14px">No devices found on any OS.</p>`;
    return;
  }

  const needsSync = report.devices.filter((d) => d.status === "diverged");
  const rest = report.devices.filter((d) => d.status !== "diverged");

  let html = "";
  if (needsSync.length) {
    html +=
      `<div class="group-header warn">Needs sync (${needsSync.length})</div>` +
      needsSync.map(deviceRow).join("");
  }
  if (rest.length) {
    html +=
      `<div class="group-header">No action needed (${rest.length})</div>` +
      rest.map(deviceRow).join("");
  }
  el.innerHTML = html;

  el.querySelectorAll("input[data-mac]").forEach((cb) => {
    cb.addEventListener("click", (e) => e.stopPropagation());
    cb.addEventListener("change", updateSyncButton);
  });
  el.querySelectorAll(".dev-main").forEach((main) => {
    main.addEventListener("click", () => {
      const detail = main.nextElementSibling;
      detail.hidden = !detail.hidden;
      main.querySelector(".caret").textContent = detail.hidden ? "▾" : "▴";
    });
  });
}

function deviceRow(d) {
  const checkbox =
    d.status === "diverged"
      ? `<input type="checkbox" data-mac="${esc(d.device)}" checked>`
      : `<span class="cb-spacer"></span>`;
  const primary = d.name
    ? `<span class="dev-primary">${esc(d.name)}</span><span class="dev-mac">${esc(d.device)}</span>`
    : `<span class="dev-primary dev-mac">${esc(d.device)}</span>`;
  const dots = d.per_source
    .map(
      (ps) =>
        `<span class="per-src ${ps.present ? "present" : "absent"}">` +
          `${esc(ps.label)} <span class="dot">${ps.present ? "●" : "○"}</span>` +
        `</span>`,
    )
    .join("");
  return `
    <div class="device-row ${d.status}">
      <div class="dev-main">
        ${checkbox}
        ${primary}
        <span class="dev-status">${statusLabel(d)}</span>
        <span class="dev-sources">${dots}</span>
        <span class="caret">▾</span>
      </div>
      <div class="dev-detail" hidden>${detailHtml(d)}</div>
    </div>
  `;
}

function detailHtml(d) {
  const rows = d.per_source
    .map((ps) => {
      if (!ps.present) {
        return `<div class="detail-row"><span class="detail-src">${esc(ps.label)}</span><span class="muted">not paired</span></div>`;
      }
      const keys = ps.keys
        .map((k) => `${esc(k.kind)} <span class="dev-mac">${esc(k.hex_prefix)}…</span>`)
        .join(", ");
      const when = ps.modified_epoch
        ? new Date(ps.modified_epoch * 1000).toLocaleString(undefined, {
            dateStyle: "medium",
            timeStyle: "short",
          })
        : "?";
      return `<div class="detail-row"><span class="detail-src">${esc(ps.label)}</span><span>${keys}</span><span class="muted">modified ${esc(when)}</span></div>`;
    })
    .join("");
  const newest =
    d.status === "diverged" && d.newest
      ? `<div class="detail-newest">newest copy: ${esc(d.newest)}</div>`
      : "";
  return rows + newest;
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
  return "diverged";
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

$("rescan-btn").addEventListener("click", doScan);
$("sync-btn").addEventListener("click", openPreview);
$("modal-cancel").addEventListener("click", closeModal);
$("modal-confirm").addEventListener("click", doApply);

doScan();
