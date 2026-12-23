const { invoke } = window.__TAURI__.core;

const $ = (id) => document.getElementById(id);

async function doScan() {
  setStatus("scanning", "⟳", "Scanning…");
  $("rescan-btn").disabled = true;
  try {
    const report = await invoke("scan");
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

  // Source = first install; targets = the rest. Picker UI comes later.
  const source = installs[0];
  const targets = installs.slice(1);

  $("source-body").innerHTML =
    `<strong>${esc(source.label)}</strong>` +
    `<span class="muted" style="font-size:11px">${esc(source.device_count)} device${plural(source.device_count)}</span>`;

  if (targets.length === 0) {
    $("targets-body").innerHTML = `<span class="muted">No other OS detected</span>`;
  } else {
    $("targets-body").innerHTML = targets
      .map((t) => `<strong>${esc(t.label)}</strong>`)
      .join("");
  }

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
    const btn = $("sync-btn");
    btn.disabled = true;
    btn.title = "Sync action not wired yet — this is the MVP hub";
  }

  detailsToggle.hidden = report.devices.length === 0;
  renderDetails(report);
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
          ? `<input type="checkbox" checked>`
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

doScan();
