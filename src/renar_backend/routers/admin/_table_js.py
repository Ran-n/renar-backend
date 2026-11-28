#!/usr/bin/env python3
"""
Authors: Ran# <ran.hash@proton.me>
Created: 2026/11/25 09:29:07.151479
Revised: 2026/11/25 09:29:31.347361

The admin tables' shared script: sortable columns and the Refresh button
that swaps in freshly fetched rows (Users, Invite Codes).
"""

# A cell sorts by its data-sort when it has one (dates: ISO text, since the
# shown "16 Jul 2026" doesn't sort chronologically), by its text otherwise.
TABLE_JS = """
    function cellKey(row, col) {
      var cell = row.cells[col];
      if (!cell) return '';
      return cell.dataset.sort !== undefined ? cell.dataset.sort : cell.textContent.trim().replace(/\\s+/g, ' ');
    }

    // Sorts `table` on header clicks; a right click on the sorted header
    // restores the server's order. The listeners sit on the headers, which a
    // refresh never replaces, so this runs once per page. Returns the function
    // to call after the rows were replaced.
    function bindSort(table) {
      var ths = table.querySelectorAll('th[data-col]');
      var sorted = {col: null, asc: true};
      function rows() { return Array.from(table.tBodies[0].rows); }
      function rememberOrder() { rows().forEach(function (row, i) { row.dataset.order = i; }); }
      function place(compare) {
        rows().sort(compare).forEach(function (row) { table.tBodies[0].appendChild(row); });
      }
      function apply() {
        if (sorted.col === null) return;
        var numeric = ths[sorted.col].dataset.type === 'num';
        var sign = sorted.asc ? 1 : -1;
        place(function (a, b) {
          var av = cellKey(a, sorted.col), bv = cellKey(b, sorted.col);
          return sign * (numeric ? (Number(av) || 0) - (Number(bv) || 0)
                                 : av.localeCompare(bv, undefined, {sensitivity: 'base', numeric: true}));
        });
      }
      function mark() {
        ths.forEach(function (th, i) {
          th.classList.toggle('sort-asc', i === sorted.col && sorted.asc);
          th.classList.toggle('sort-desc', i === sorted.col && !sorted.asc);
          th.setAttribute('aria-sort', i !== sorted.col ? 'none' : sorted.asc ? 'ascending' : 'descending');
        });
      }
      ths.forEach(function (th, i) {
        th.addEventListener('click', function () {
          sorted = {col: i, asc: sorted.col === i ? !sorted.asc : true};
          mark();
          apply();
        });
        th.addEventListener('contextmenu', function (e) {
          if (sorted.col !== i) return;
          e.preventDefault();
          sorted = {col: null, asc: true};
          mark();
          place(function (a, b) { return a.dataset.order - b.dataset.order; });
        });
      });
      rememberOrder();
      return function () { rememberOrder(); apply(); };
    }

    // Re-fetches this page and swaps in the elements with the given ids. An
    // expired session redirects the fetch to the sign-in page: follow it.
    // Any other failure is said next to the button, never only in the console.
    async function refreshParts(ids, after) {
      var btn = document.getElementById('refresh-btn');
      var problem = document.getElementById('refresh-error');
      btn.disabled = true;
      btn.classList.add('loading');
      problem.hidden = true;
      try {
        var res = await fetch(window.location.pathname + window.location.search, {credentials: 'same-origin'});
        if (res.redirected) { window.location.assign(res.url); return; }
        if (!res.ok) throw new Error('HTTP ' + res.status);
        var doc = new DOMParser().parseFromString(await res.text(), 'text/html');
        ids.forEach(function (id) {
          document.getElementById(id).innerHTML = doc.getElementById(id).innerHTML;
        });
        after();
      } catch (e) {
        problem.textContent = 'Refresh failed: ' + e.message;
        problem.hidden = false;
      } finally {
        btn.disabled = false;
        btn.classList.remove('loading');
      }
    }
"""


def refresh_button(title: str) -> str:
    """The card header's Refresh button and the place its errors show; the
    page's script defines ``refreshTable()`` (a call to ``refreshParts``)."""
    return (
        f'<button class="btn-refresh" id="refresh-btn" type="button" onclick="refreshTable()"'
        f' title="{title}" aria-label="{title}"><span class="icon-refresh">&#x21bb;</span></button>'
        '<span class="refresh-error" id="refresh-error" role="alert" hidden></span>'
    )
