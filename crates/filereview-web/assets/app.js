/* ===== Helpers ===== */

function fmtBytes(n) {
  if (n == null) return '-';
  const v = Number(n);
  if (v === 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = Math.min(Math.floor(Math.log2(Math.abs(v)) / 10), units.length - 1);
  return (v / Math.pow(1024, i)).toFixed(i === 0 ? 0 : 1) + ' ' + units[i];
}

function fmtDate(ts) {
  if (ts == null) return '-';
  const d = new Date(Number(ts) * 1000);
  if (isNaN(d.getTime())) return '-';
  return d.toISOString().slice(0, 16).replace('T', ' ');
}

function fmtNow() {
  return new Date().toISOString().slice(11, 19);
}

// Minimal DOM builder: el(tag, attrs?, ...children)
function el(tag, attrs) {
  const node = document.createElement(tag);
  let children = [];
  if (attrs && typeof attrs === 'object' && !Array.isArray(attrs) && !(attrs instanceof Node)) {
    for (const [k, v] of Object.entries(attrs)) {
      if (k === 'className') { node.className = v; }
      else if (k === 'textContent') { node.textContent = v; }
      else if (k === 'innerHTML') { node.innerHTML = v; }
      else if (typeof v === 'function') { node.addEventListener(k.replace(/^on/, '').toLowerCase(), v); }
      else { node.setAttribute(k, v); }
    }
    children = Array.from(arguments).slice(2);
  } else {
    children = Array.from(arguments).slice(1);
  }
  for (const c of children) {
    if (c == null) continue;
    if (c instanceof Node) node.appendChild(c);
    else node.appendChild(document.createTextNode(String(c)));
  }
  return node;
}

// Fetch JSON wrapper
async function j(method, path, body) {
  const opts = { method, headers: { 'Content-Type': 'application/json' } };
  if (body !== undefined) opts.body = JSON.stringify(body);
  const res = await fetch(path, opts);
  if (!res.ok) {
    const text = await res.text();
    throw new Error(text || res.statusText);
  }
  const ct = res.headers.get('content-type') || '';
  if (ct.includes('application/json')) return res.json();
  return res.text();
}

function toast(msg) {
  const t = el('div', { className: 'toast', textContent: msg });
  document.getElementById('toast-container').appendChild(t);
  setTimeout(() => t.remove(), 3500);
}

function showModal(content) {
  const overlay = document.getElementById('modal-overlay');
  const box = document.getElementById('modal-box');
  box.innerHTML = '';
  if (content instanceof Node) box.appendChild(content);
  else box.innerHTML = content;
  overlay.classList.remove('hidden');
}

function closeModal() {
  document.getElementById('modal-overlay').classList.add('hidden');
  document.getElementById('modal-box').innerHTML = '';
}

// Close modal on overlay click
document.getElementById('modal-overlay').addEventListener('click', function(e) {
  if (e.target === this) closeModal();
});

/* ===== Router ===== */

const routes = {
  '/dashboard': renderDashboard,
  '/roots': renderRoots,
  '/browse': renderBrowse,
  '/duplicates': renderDuplicates,
  '/similar': renderSimilar,
  '/quarantine': renderQuarantine,
  '/settings': renderSettings,
};

function getHash() {
  const h = location.hash.replace(/^#/, '') || '/dashboard';
  return h.startsWith('/') ? h : '/' + h;
}

function navigate() {
  const path = getHash();
  document.querySelectorAll('#topnav a').forEach(a => {
    a.classList.toggle('active', a.getAttribute('href') === '#' + path);
  });
  // Close drawer when navigating
  const dr = document.getElementById('drawer');
  if (dr) dr.classList.remove('open');
  const fn = routes[path] || renderDashboard;
  fn(document.getElementById('page'));
}

window.addEventListener('hashchange', navigate);
window.addEventListener('load', navigate);

/* ===== Drawer ===== */

function ensureDrawer() {
  let dr = document.getElementById('drawer');
  if (!dr) {
    dr = el('div', { id: 'drawer' });
    document.body.appendChild(dr);
  }
  return dr;
}

function openDrawer(row) {
  const dr = ensureDrawer();
  dr.innerHTML = '';

  const fields = [
    ['Name', row.name],
    ['Path', row.path, true],
    ['Size', fmtBytes(row.size_bytes)],
    ['Extension', row.extension || '-'],
    ['MIME', row.mime || '-'],
    ['Modified', fmtDate(row.modified)],
    ['Owner', row.owner_name || '-'],
    ['SHA256', row.sha256, true],
  ];

  const title = el('div', { className: 'drawer-title', textContent: row.name || 'File Detail' });
  dr.appendChild(title);

  for (const [label, val, mono] of fields) {
    const wrap = el('div', { className: 'field-row' });
    wrap.appendChild(el('div', { className: 'field-label', textContent: label }));
    const valEl = el('div', { className: 'field-val' + (mono ? ' mono' : ''), textContent: val || '-' });
    wrap.appendChild(valEl);
    dr.appendChild(wrap);
  }

  // metadata_json
  if (row.metadata_json) {
    const wrap = el('div', { className: 'field-row' });
    wrap.appendChild(el('div', { className: 'field-label', textContent: 'Metadata' }));
    let pretty = row.metadata_json;
    try { pretty = JSON.stringify(JSON.parse(row.metadata_json), null, 2); } catch (_) {}
    const pre = el('pre', { className: 'mono', style: 'font-size:0.7rem;overflow:auto;max-height:120px' });
    pre.textContent = pretty;
    wrap.appendChild(pre);
    dr.appendChild(wrap);
  }

  // Description textarea
  dr.appendChild(el('div', { className: 'field-label', style: 'margin-top:0.75rem', textContent: 'Description' }));
  const ta = el('textarea', { style: 'width:100%;margin-top:0.25rem;min-height:80px' });
  ta.value = row.ai_description || '';
  dr.appendChild(ta);

  const saveBtn = el('button', { className: 'btn-primary', style: 'margin-top:0.5rem' }, 'Save');
  saveBtn.addEventListener('click', async () => {
    try {
      await j('POST', '/api/annotate', { path: row.path, description: ta.value });
      toast('Description saved');
      row.ai_description = ta.value;
    } catch (e) {
      toast('Error: ' + e.message);
    }
  });

  const genBtn = el('button', { className: 'btn-secondary', style: 'margin-top:0.5rem' }, 'Generate description (Ollama)');
  genBtn.addEventListener('click', async () => {
    genBtn.disabled = true;
    genBtn.textContent = 'Generating...';
    try {
      const result = await j('POST', '/api/describe/generate', { path: row.path });
      ta.value = result.description || '';
      row.ai_description = ta.value;
      toast('Description generated by ' + (result.provider || 'ollama') + ' in ' + (result.elapsed_seconds || 0).toFixed(1) + 's');
    } catch (e) {
      toast('Generate error: ' + e.message);
    } finally {
      genBtn.disabled = false;
      genBtn.textContent = 'Generate description (Ollama)';
    }
  });

  const closeBtn = el('button', { className: 'btn-secondary', style: 'margin-top:0.5rem;margin-left:0.5rem' }, 'Close');
  closeBtn.addEventListener('click', () => dr.classList.remove('open'));

  const btnRow = el('div', { style: 'display:flex;gap:0.5rem;margin-top:0.5rem;flex-wrap:wrap' }, saveBtn, genBtn, closeBtn);
  dr.appendChild(btnRow);

  dr.classList.add('open');
}

/* ===== Page 1: Dashboard ===== */

let _sseSource = null;

function renderDashboard(page) {
  page.innerHTML = '';
  page.appendChild(el('h2', {}, 'Dashboard'));

  const statRow = el('div', { className: 'stat-row' });
  page.appendChild(statRow);

  function statCard(label, id) {
    const card = el('div', { className: 'stat-card' });
    card.appendChild(el('div', { className: 'stat-label', textContent: label }));
    card.appendChild(el('div', { className: 'stat-value', id, textContent: '...' }));
    statRow.appendChild(card);
  }

  statCard('Files', 'stat-files');
  statCard('Total Size', 'stat-bytes');
  statCard('Hashed', 'stat-hashed');
  statCard('Quarantined (active)', 'stat-quarantined');

  // Scan progress panel
  const scanCard = el('div', { className: 'card' });
  scanCard.appendChild(el('div', { className: 'card-header', textContent: 'Scan Progress' }));
  const log = el('div', { className: 'log-panel', id: 'scan-log' });
  scanCard.appendChild(log);
  page.appendChild(scanCard);

  // Load stats
  j('GET', '/api/stats').then(d => {
    const f = document.getElementById('stat-files');
    const b = document.getElementById('stat-bytes');
    const h = document.getElementById('stat-hashed');
    if (f) f.textContent = d.files != null ? d.files.toLocaleString() : '-';
    if (b) b.textContent = fmtBytes(d.bytes);
    if (h) h.textContent = d.hashed != null ? d.hashed.toLocaleString() : '-';
  }).catch(e => { toast('Stats error: ' + e.message); });

  j('GET', '/api/quarantine?active_only=true').then(d => {
    const q = document.getElementById('stat-quarantined');
    if (q) q.textContent = Array.isArray(d) ? d.length.toLocaleString() : '-';
  }).catch(() => {});

  // SSE
  if (_sseSource) { _sseSource.close(); _sseSource = null; }

  function connectSSE() {
    if (!document.getElementById('scan-log')) return; // navigated away
    const es = new EventSource('/api/scan/events');
    _sseSource = es;
    es.onmessage = function(evt) {
      const logEl = document.getElementById('scan-log');
      if (!logEl) { es.close(); return; }
      let text = evt.data;
      try {
        const d = JSON.parse(evt.data);
        text = '[' + fmtNow() + '] ' + (d.event || '') + (d.root ? ' ' + d.root : '');
      } catch (_) {}
      const line = el('div', { className: 'log-line', textContent: text });
      logEl.appendChild(line);
      // Keep max 20 lines
      while (logEl.children.length > 20) logEl.removeChild(logEl.firstChild);
      logEl.scrollTop = logEl.scrollHeight;
    };
    es.onerror = function() {
      es.close();
      _sseSource = null;
      setTimeout(connectSSE, 2000);
    };
  }

  connectSSE();
}

/* ===== Page 2: Scan Roots ===== */

function renderRoots(page) {
  page.innerHTML = '';
  page.appendChild(el('h2', {}, 'Scan Roots'));

  // Add root form
  const formCard = el('div', { className: 'card' });
  formCard.appendChild(el('div', { className: 'card-header', textContent: 'Add Root' }));
  const pathInput = el('input', { type: 'text', placeholder: '/path/to/scan', style: 'width:320px' });
  const addBtn = el('button', { className: 'btn-primary' }, 'Add Root');
  const errMsg = el('div', { className: 'error-msg hidden' });

  formCard.appendChild(el('div', { className: 'form-row' }, pathInput, addBtn));
  formCard.appendChild(errMsg);
  page.appendChild(formCard);

  // Table
  const tableCard = el('div', { className: 'card' });
  const tblWrap = el('div', { className: 'tbl-wrap' });
  tableCard.appendChild(tblWrap);
  page.appendChild(tableCard);

  let rootsData = [];

  function renderTable() {
    tblWrap.innerHTML = '';
    if (rootsData.length === 0) {
      tblWrap.appendChild(el('div', { className: 'muted', style: 'padding:1rem 0' }, 'No scan roots configured.'));
      return;
    }
    const tbl = el('table');
    const thead = el('thead');
    thead.appendChild(el('tr', {},
      el('th', {}, 'Root'),
      el('th', {}, 'Added'),
      el('th', {}, 'Network'),
      el('th', {}, 'Readonly'),
      el('th', {}, 'Last Scan'),
      el('th', {}, 'Actions')
    ));
    tbl.appendChild(thead);
    const tbody = el('tbody');
    for (const r of rootsData) {
      const tr = el('tr');
      tr.appendChild(el('td', { className: 'mono' }, r.root || '-'));
      tr.appendChild(el('td', {}, fmtDate(r.added_at)));
      tr.appendChild(el('td', {}, r.is_network ? 'Yes' : 'No'));
      tr.appendChild(el('td', {}, r.readonly ? 'Yes' : 'No'));
      tr.appendChild(el('td', {}, fmtDate(r.last_scanned)));

      const scanBtn = el('button', { className: 'btn-secondary btn-sm' }, 'Scan now');
      scanBtn.addEventListener('click', async () => {
        try {
          toast('Scanning ' + r.root + '...');
          await j('POST', '/api/scan', { root: r.root });
          toast('Scan complete: ' + r.root);
        } catch (e) { toast('Scan error: ' + e.message); }
      });

      const removeBtn = el('button', { className: 'btn-danger btn-sm', style: 'margin-left:0.4rem' }, 'Remove');
      removeBtn.addEventListener('click', async () => {
        try {
          await j('DELETE', '/api/roots?path=' + encodeURIComponent(r.root));
          rootsData = rootsData.filter(x => x.root !== r.root);
          renderTable();
          toast('Removed ' + r.root);
        } catch (e) { toast('Remove error: ' + e.message); }
      });

      tr.appendChild(el('td', {}, scanBtn, removeBtn));
      tbody.appendChild(tr);
    }
    tbl.appendChild(tbody);
    tblWrap.appendChild(tbl);
  }

  async function loadRoots() {
    try {
      const data = await j('GET', '/api/roots');
      rootsData = Array.isArray(data) ? data : [];
      renderTable();
    } catch (e) { toast('Load error: ' + e.message); }
  }

  addBtn.addEventListener('click', async () => {
    errMsg.classList.add('hidden');
    const path = pathInput.value.trim();
    if (!path) return;
    try {
      await j('POST', '/api/roots', { path });
      pathInput.value = '';
      toast('Added root: ' + path);
      await loadRoots();
    } catch (e) {
      errMsg.textContent = e.message;
      errMsg.classList.remove('hidden');
    }
  });

  loadRoots();
}

/* ===== Page 3: Browse ===== */

function renderBrowse(page) {
  page.innerHTML = '';
  page.appendChild(el('h2', {}, 'Browse Files'));

  // Filter bar
  const filterCard = el('div', { className: 'card' });
  const whereInput = el('input', { type: 'text', style: 'width:320px', value: '1=1' });
  whereInput.setAttribute('value', '1=1');
  const limitInput = el('input', { type: 'number', style: 'width:80px', value: '100' });
  const applyBtn = el('button', { className: 'btn-primary' }, 'Apply');
  filterCard.appendChild(el('div', { className: 'form-row' },
    el('label', {}, 'WHERE '), whereInput,
    el('label', {}, ' LIMIT '), limitInput,
    applyBtn
  ));
  page.appendChild(filterCard);

  const tableCard = el('div', { className: 'card' });
  const tblWrap = el('div', { className: 'tbl-wrap' });
  tableCard.appendChild(tblWrap);
  page.appendChild(tableCard);

  let rowsData = [];
  let sortCol = null;
  let sortAsc = true;

  const cols = [
    { key: 'name', label: 'Name' },
    { key: 'path', label: 'Path', mono: true },
    { key: 'size_bytes', label: 'Size', fmt: fmtBytes },
    { key: 'extension', label: 'Ext' },
    { key: 'mime', label: 'MIME' },
    { key: 'modified', label: 'Modified', fmt: fmtDate },
    { key: 'owner_name', label: 'Owner' },
  ];

  function sortedRows() {
    if (!sortCol) return rowsData;
    const col = cols.find(c => c.key === sortCol);
    return [...rowsData].sort((a, b) => {
      let va = a[sortCol], vb = b[sortCol];
      if (col && col.fmt === fmtBytes) { va = Number(va) || 0; vb = Number(vb) || 0; }
      if (va < vb) return sortAsc ? -1 : 1;
      if (va > vb) return sortAsc ? 1 : -1;
      return 0;
    });
  }

  function renderTable() {
    tblWrap.innerHTML = '';
    if (rowsData.length === 0) {
      tblWrap.appendChild(el('div', { className: 'muted', style: 'padding:1rem 0' }, 'No results.'));
      return;
    }
    const tbl = el('table');
    const thead = el('thead');
    const htr = el('tr');
    for (const col of cols) {
      const th = el('th', {}, col.label + (sortCol === col.key ? (sortAsc ? ' ^' : ' v') : ''));
      th.addEventListener('click', () => {
        if (sortCol === col.key) sortAsc = !sortAsc;
        else { sortCol = col.key; sortAsc = true; }
        renderTable();
      });
      htr.appendChild(th);
    }
    thead.appendChild(htr);
    tbl.appendChild(thead);

    const tbody = el('tbody');
    for (const row of sortedRows()) {
      const tr = el('tr');
      tr.style.cursor = 'pointer';
      for (const col of cols) {
        const val = row[col.key];
        const display = col.fmt ? col.fmt(val) : (val != null ? String(val) : '-');
        tr.appendChild(el('td', { className: col.mono ? 'mono' : '' }, display));
      }
      tr.addEventListener('click', () => openDrawer(row));
      tbody.appendChild(tr);
    }
    tbl.appendChild(tbody);
    tblWrap.appendChild(tbl);
  }

  async function doQuery() {
    const where = whereInput.value.trim() || '1=1';
    const limit = parseInt(limitInput.value, 10) || 100;
    try {
      const data = await j('POST', '/api/query', { where_sql: where, limit });
      rowsData = Array.isArray(data) ? data : [];
      renderTable();
    } catch (e) { toast('Query error: ' + e.message); }
  }

  applyBtn.addEventListener('click', doQuery);
  doQuery();
}

/* ===== Page 4: Duplicates ===== */

function renderDuplicates(page) {
  page.innerHTML = '';
  page.appendChild(el('h2', {}, 'Duplicates'));

  const topBar = el('div', { style: 'margin-bottom:1rem' });
  const findBtn = el('button', { className: 'btn-primary' }, 'Find Duplicates');
  topBar.appendChild(findBtn);
  page.appendChild(topBar);

  const content = el('div');
  page.appendChild(content);

  // Sticky footer
  const footer = el('div', { id: 'sticky-footer', className: 'hidden' });
  const footerLabel = el('span', { className: 'muted' }, '0 selected');
  const quarBtn = el('button', { className: 'btn-danger' }, 'Quarantine Selected');
  footer.appendChild(footerLabel);
  footer.appendChild(quarBtn);
  page.appendChild(footer);

  let groupsData = [];

  function countSelected() {
    return page.querySelectorAll('input[type="checkbox"].dup-cb:checked').length;
  }

  function updateFooter() {
    const n = countSelected();
    footerLabel.textContent = n + ' selected';
    footer.classList.toggle('hidden', n === 0);
  }

  function renderGroups() {
    content.innerHTML = '';
    if (groupsData.length === 0) {
      content.appendChild(el('div', { className: 'muted' }, 'No duplicate groups found.'));
      footer.classList.add('hidden');
      return;
    }

    for (const group of groupsData) {
      const card = el('div', { className: 'card dup-card', 'data-sha': group.sha256 || '' });
      const sha8 = (group.sha256 || '????????').slice(0, 8);
      const copies = Array.isArray(group.copies) ? group.copies : [];
      const totalBytes = (group.size_bytes || 0) * copies.length;

      card.appendChild(el('div', { className: 'dup-header' },
        sha8 + '  -  ' + copies.length + ' copies  -  ' + fmtBytes(totalBytes)
      ));

      for (const copy of copies) {
        const verdict = copy.verdict || '';
        const isDelete = /delete/i.test(verdict);
        const row = el('div', { style: 'display:flex;align-items:flex-start;gap:0.5rem;margin-bottom:0.4rem' });
        const cb = el('input', { type: 'checkbox', className: 'dup-cb', 'data-path': copy.path || '' });
        cb.checked = isDelete;
        cb.addEventListener('change', updateFooter);

        const badge = el('span', { className: 'badge ' + (isDelete ? 'badge-delete' : 'badge-keep') },
          isDelete ? 'DELETE' : 'KEEP'
        );
        const pathEl = el('span', { className: 'mono', style: 'flex:1;word-break:break-all' }, copy.path || '-');
        const reasonEl = el('span', { className: 'muted', style: 'font-size:0.75rem' }, copy.reason || '');

        const info = el('div', { style: 'flex:1' }, pathEl, el('br'), reasonEl);
        row.appendChild(cb);
        row.appendChild(badge);
        row.appendChild(info);
        card.appendChild(row);
      }
      content.appendChild(card);
    }

    updateFooter();
  }

  quarBtn.addEventListener('click', async () => {
    const checked = Array.from(page.querySelectorAll('input.dup-cb:checked'));
    const paths = checked.map(cb => cb.getAttribute('data-path')).filter(Boolean);
    if (paths.length === 0) return;
    try {
      await j('POST', '/api/quarantine', { paths, reason: 'duplicate cleanup' });
      toast('Quarantined ' + paths.length + ' files');
      // Remove from view: remove any card whose all checkboxes' paths are quarantined
      const pathSet = new Set(paths);
      for (const card of Array.from(content.querySelectorAll('.dup-card'))) {
        const cbs = Array.from(card.querySelectorAll('.dup-cb'));
        if (cbs.every(cb => pathSet.has(cb.getAttribute('data-path')))) {
          card.remove();
        } else {
          // Remove individual rows
          for (const cb of cbs) {
            if (pathSet.has(cb.getAttribute('data-path'))) {
              cb.closest('div[style]').remove();
            }
          }
        }
      }
      updateFooter();
    } catch (e) { toast('Quarantine error: ' + e.message); }
  });

  findBtn.addEventListener('click', async () => {
    content.innerHTML = '';
    content.appendChild(el('div', { className: 'searching' }, 'Searching...'));
    footer.classList.add('hidden');
    try {
      const data = await j('POST', '/api/duplicates', { min_size_bytes: 0 });
      groupsData = Array.isArray(data) ? data : [];
      // Log shape for debugging
      if (groupsData.length > 0 && groupsData[0].copies && groupsData[0].copies.length > 0) {
        console.log('[duplicates] verdict shape sample:', groupsData[0].copies[0].verdict);
      }
      renderGroups();
    } catch (e) {
      content.innerHTML = '';
      toast('Error: ' + e.message);
    }
  });
}

/* ===== Page 5: Similar Names ===== */

function renderSimilar(page) {
  page.innerHTML = '';
  page.appendChild(el('h2', {}, 'Similar Names'));

  const topBar = el('div', { style: 'margin-bottom:1rem' });
  const findBtn = el('button', { className: 'btn-primary' }, 'Find Similar Names');
  topBar.appendChild(findBtn);
  page.appendChild(topBar);

  const content = el('div');
  page.appendChild(content);

  findBtn.addEventListener('click', async () => {
    content.innerHTML = '';
    content.appendChild(el('div', { className: 'searching' }, 'Searching...'));
    try {
      const data = await j('POST', '/api/similar-names', {});
      const groups = Array.isArray(data) ? data : [];
      content.innerHTML = '';

      if (groups.length === 0) {
        content.appendChild(el('div', { className: 'muted' }, 'No similar name groups found.'));
        return;
      }

      for (const group of groups) {
        const card = el('div', { className: 'card' });
        const stem = group.stem || group.name || '(unknown)';
        const ext = group.extension || group.ext || '';
        const headerText = ext ? stem + '.' + ext : stem;
        card.appendChild(el('div', { className: 'card-header', textContent: headerText }));

        const files = Array.isArray(group.files) ? group.files : [];
        for (const f of files) {
          const path = typeof f === 'string' ? f : (f.path || '-');
          const size = typeof f === 'object' ? fmtBytes(f.size_bytes) : '';
          const row = el('div', { style: 'display:flex;justify-content:space-between;padding:0.2rem 0' });
          row.appendChild(el('span', { className: 'mono', style: 'flex:1;word-break:break-all' }, path));
          if (size) row.appendChild(el('span', { className: 'muted', style: 'margin-left:1rem' }, size));
          card.appendChild(row);
        }
        content.appendChild(card);
      }
    } catch (e) {
      content.innerHTML = '';
      toast('Error: ' + e.message);
    }
  });
}

/* ===== Page 6: Quarantine ===== */

function renderQuarantine(page) {
  page.innerHTML = '';
  page.appendChild(el('h2', {}, 'Quarantine'));

  const content = el('div');
  page.appendChild(content);

  async function load() {
    content.innerHTML = '';
    content.appendChild(el('div', { className: 'muted' }, 'Loading...'));
    try {
      const data = await j('GET', '/api/quarantine?active_only=false');
      const entries = Array.isArray(data) ? data : [];
      content.innerHTML = '';

      if (entries.length === 0) {
        content.appendChild(el('div', { className: 'muted' }, 'No quarantine entries.'));
        return;
      }

      // Group by batch_id
      const batches = new Map();
      for (const entry of entries) {
        const bid = entry.batch_id || 'unknown';
        if (!batches.has(bid)) batches.set(bid, []);
        batches.get(bid).push(entry);
      }

      for (const [batchId, bEntries] of batches) {
        const first = bEntries[0];
        const movedAt = fmtDate(first.moved_at || first.quarantined_at);
        const reason = first.reason || '-';
        const bid8 = batchId.slice(0, 8);

        const card = el('div', { className: 'card' });

        const header = el('div', { style: 'display:flex;justify-content:space-between;align-items:center;margin-bottom:0.5rem' });
        const info = el('div');
        info.appendChild(el('div', { className: 'card-header', textContent: 'Batch: ' + bid8 }));
        info.appendChild(el('div', { className: 'muted', style: 'font-size:0.75rem' }, movedAt + '  |  ' + reason + '  |  ' + bEntries.length + ' files'));
        header.appendChild(info);

        const btnGroup = el('div', { style: 'display:flex;gap:0.5rem' });

        const restoreBtn = el('button', { className: 'btn-secondary btn-sm' }, 'Restore Batch');
        restoreBtn.addEventListener('click', async () => {
          try {
            await j('POST', '/api/quarantine/restore', { batch_id: batchId });
            toast('Batch ' + bid8 + ' restored');
            await load();
          } catch (e) { toast('Restore error: ' + e.message); }
        });
        btnGroup.appendChild(restoreBtn);

        const deleteBtn = el('button', { className: 'btn-danger btn-sm' }, 'Delete to Trash');
        deleteBtn.addEventListener('click', () => openDeleteModal(batchId, bid8, bEntries, load));
        btnGroup.appendChild(deleteBtn);

        header.appendChild(btnGroup);
        card.appendChild(header);

        // File rows
        for (const entry of bEntries) {
          const status = computeStatus(entry);
          const row = el('div', { style: 'display:flex;align-items:center;gap:0.5rem;padding:0.25rem 0;border-top:1px solid #f1f5f9' });
          row.appendChild(el('span', { className: 'badge badge-' + status }, status));
          const paths = el('span', { className: 'mono', style: 'font-size:0.75rem;flex:1' },
            (entry.original_path || '-') + ' -> ' + (entry.quarantine_path || '-')
          );
          row.appendChild(paths);
          card.appendChild(row);
        }

        content.appendChild(card);
      }
    } catch (e) {
      content.innerHTML = '';
      toast('Load error: ' + e.message);
    }
  }

  function computeStatus(entry) {
    if (entry.deleted_at) return 'deleted';
    if (entry.restored_at) return 'restored';
    return 'active';
  }

  load();
}

/* ===== Page 7: Settings ===== */

function renderSettings(page) {
  page.innerHTML = '';
  page.appendChild(el('h2', {}, 'Settings'));

  const card = el('div', { className: 'card' });
  card.appendChild(el('div', { className: 'card-header', textContent: 'AI Provider Configuration' }));

  const providerLabel = el('label', {}, 'Provider ');
  const providerSel = el('select', { style: 'margin-left:0.5rem;margin-right:1rem' },
    el('option', { value: 'ollama' }, 'ollama'),
    el('option', { value: 'claude_snippet' }, 'claude_snippet')
  );
  const modelLabel = el('label', {}, 'Model ');
  const modelInput = el('input', { type: 'text', style: 'width:200px;margin-left:0.5rem' });
  const urlLabel = el('label', {}, 'Ollama URL ');
  const urlInput = el('input', { type: 'text', style: 'width:280px;margin-left:0.5rem' });

  const formRow1 = el('div', { className: 'form-row', style: 'flex-wrap:wrap;gap:0.75rem;align-items:center' },
    providerLabel, providerSel,
    modelLabel, modelInput
  );
  const formRow2 = el('div', { className: 'form-row', style: 'flex-wrap:wrap;gap:0.75rem;align-items:center;margin-top:0.5rem' },
    urlLabel, urlInput
  );
  card.appendChild(formRow1);
  card.appendChild(formRow2);

  const saveBtn = el('button', { className: 'btn-primary', style: 'margin-top:1rem' }, 'Save');
  card.appendChild(saveBtn);
  page.appendChild(card);

  // Load current config
  j('GET', '/api/config').then(cfg => {
    if (cfg.provider) providerSel.value = cfg.provider;
    if (cfg.ollama && cfg.ollama.model) modelInput.value = cfg.ollama.model;
    if (cfg.ollama && cfg.ollama.url) urlInput.value = cfg.ollama.url;
  }).catch(e => { toast('Config load error: ' + e.message); });

  saveBtn.addEventListener('click', async () => {
    const provider = providerSel.value;
    const model = modelInput.value.trim();
    const url = urlInput.value.trim();
    if (!model) { toast('Model name is required'); return; }
    if (!url) { toast('Ollama URL is required'); return; }
    try {
      // Fetch current config to preserve other fields (timeout_secs, max_input_chars)
      const existing = await j('GET', '/api/config');
      const updated = Object.assign({}, existing, {
        provider,
        ollama: Object.assign({}, existing.ollama || {}, { model, url }),
      });
      await j('POST', '/api/config', updated);
      toast('Settings saved');
    } catch (e) { toast('Save error: ' + e.message); }
  });
}

function openDeleteModal(batchId, bid8, entries, onDone) {
  const activePaths = entries
    .filter(e => !e.deleted_at && !e.restored_at)
    .map(e => e.quarantine_path)
    .filter(Boolean);

  const wrap = el('div');
  wrap.appendChild(el('div', { className: 'modal-title', textContent: 'Delete to Trash: Batch ' + bid8 }));

  const infoEl = el('div', { className: 'muted', textContent: 'Preparing...' });
  wrap.appendChild(infoEl);

  const warningEl = el('div', { className: 'error-msg', style: 'margin-top:0.5rem' });
  wrap.appendChild(warningEl);

  const actions = el('div', { className: 'modal-actions' });
  const confirmBtn = el('button', { className: 'btn-danger hidden' }, 'Confirm Delete');
  const cancelBtn = el('button', { className: 'btn-secondary' }, 'Cancel');
  cancelBtn.addEventListener('click', closeModal);
  actions.appendChild(confirmBtn);
  actions.appendChild(cancelBtn);
  wrap.appendChild(actions);

  showModal(wrap);

  if (activePaths.length === 0) {
    infoEl.textContent = 'No active files to delete in this batch.';
    return;
  }

  let token = null;

  j('POST', '/api/delete/prepare', { paths: activePaths }).then(d => {
    token = d.confirm_token;
    infoEl.textContent = (d.file_count || activePaths.length) + ' files  |  ' + fmtBytes(d.total_bytes);
    if (d.warning) {
      warningEl.textContent = d.warning;
    }
    confirmBtn.classList.remove('hidden');
    confirmBtn.addEventListener('click', async () => {
      if (!token) return;
      try {
        await j('POST', '/api/delete/confirm', { confirm_token: token });
        closeModal();
        toast('Batch ' + bid8 + ' deleted');
        if (onDone) await onDone();
      } catch (e) { toast('Delete error: ' + e.message); }
    });
  }).catch(e => {
    infoEl.textContent = 'Error preparing delete: ' + e.message;
  });
}
