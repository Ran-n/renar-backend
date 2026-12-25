    // navigator.clipboard needs a secure context (https, or localhost) and in
    // some browsers a user gesture; neither holds for an automatic copy right
    // after page load, so fall back to the execCommand('copy') trick, which
    // works synchronously against a plain textarea instead.
    function copyText(text) {
      if (navigator.clipboard && window.isSecureContext) {
        return navigator.clipboard.writeText(text);
      }
      return new Promise(function (resolve, reject) {
        var ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.focus();
        ta.select();
        var ok = false;
        try {
          ok = document.execCommand('copy');
        } catch (e) {
          ok = false;
        }
        document.body.removeChild(ta);
        if (ok) resolve(); else reject(new Error('copy failed'));
      });
    }

    function bindCopyButtons(root) {
      root.querySelectorAll('.btn-copy').forEach(function (btn) {
        btn.addEventListener('click', function () {
          copyText(btn.dataset.code).then(function () {
            var orig = btn.textContent;
            btn.textContent = 'Copied';
            setTimeout(function () { btn.textContent = orig; }, 1200);
          }).catch(function () { btn.textContent = 'Copy failed'; });
        });
      });
    }
    bindCopyButtons(document);

    // auto-copy the code to the clipboard right after it's generated
    var justGenerated = document.querySelector('.just-generated-code');
    if (justGenerated) {
      copyText(justGenerated.textContent).catch(function () {
        // some browsers only copy after a click; the Copy button beside it is one
        document.querySelector('.just-generated-label').textContent = 'Generated, press Copy';
      });
    }

    // auto-hide the "just generated" banner after a few seconds so it
    // doesn't linger once the code has been copied/noted
    var flashEl = document.querySelector('.just-generated');
    if (flashEl) {
      setTimeout(function () {
        flashEl.style.opacity = '0';
        setTimeout(function () { flashEl.remove(); }, 400);
      }, 8000);
    }

    // Search box + status chips filter the invites table client-side.
    var _invStatusFilter = '';
    function applyInviteFilters() {
      var q = document.getElementById('invite-search').value.trim().toLowerCase();
      var tbody = document.getElementById('invites-tbody');
      tbody.querySelectorAll('tr[data-status]').forEach(function (row) {
        var matchesStatus = !_invStatusFilter || row.dataset.status === _invStatusFilter;
        var matchesSearch = !q || row.dataset.search.indexOf(q) !== -1;
        row.style.display = (matchesStatus && matchesSearch) ? '' : 'none';
      });
    }
    document.getElementById('invite-search').addEventListener('input', applyInviteFilters);
    document.querySelectorAll('#invite-status-filter .chip').forEach(function (chip) {
      chip.addEventListener('click', function () {
        document.querySelectorAll('#invite-status-filter .chip').forEach(function (c) {
          c.classList.remove('active');
        });
        chip.classList.add('active');
        _invStatusFilter = chip.dataset.statusFilter;
        applyInviteFilters();
      });
    });
