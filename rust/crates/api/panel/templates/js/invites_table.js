    var resortInvites = bindSort(document.getElementById('invites-table'));
    function refreshTable() {
      return refreshParts(['invites-tbody', 'invites-stats', 'pill-invites'], function () {
        var tbody = document.getElementById('invites-tbody');
        bindCopyButtons(tbody);
        bindChipGroups(tbody);
        bindExpirySubmitFix(tbody);
        bindRestorePanels(tbody);
        applyInviteFilters();
        resortInvites();
      });
    }

    // Chip groups: clicking a preset sets the paired hidden input's value;
    // "Custom..." instead reveals that input for direct editing, and makes it
    // required: an empty one means "unlimited" or "never" to the server. The
    // preset active on load is applied at once, so a form sent without
    // touching the chips carries the browser's own 24 hours. Shared by
    // the create-invite form and every per-row restore-expiry form, and
    // re-bound after refreshInvites() swaps the table body in (new/changed
    // rows bring their own unbound chip groups).
    function bindChipGroups(root) {
      root.querySelectorAll('.chip-group').forEach(function (group) {
        if (group.dataset.bound) return;
        group.dataset.bound = '1';
        var input = document.getElementById(group.dataset.for);
        var chips = group.querySelectorAll('.chip');
        chips.forEach(function (chip) {
          chip.addEventListener('click', function () {
            chips.forEach(function (c) { c.classList.remove('active'); });
            if (chip.dataset.custom) {
              chip.classList.add('active');
              input.hidden = false;
              input.required = true;
              input.value = '';
              input.focus();
              return;
            }
            input.hidden = true;
            input.required = false;
            if (input.type === 'datetime-local') {
              if (chip.dataset.hours) {
                var d = new Date(Date.now() + Number(chip.dataset.hours) * 3600000);
                d.setSeconds(0, 0);
                input.value = new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
              } else {
                input.value = '';
              }
            } else {
              input.value = chip.dataset.value;
            }
            chip.classList.add('active');
          });
        });
        group.querySelector('.chip.active').click();
      });
    }
    bindChipGroups(document);

    // datetime-local has no timezone: its value is the user's local wall-clock
    // digits. The chip presets rely on that to *display* correctly, but the
    // server stores expires_at as UTC — convert to a real UTC instant here,
    // right before submit, so "24 hours" actually means 24 hours. Assigning
    // a full ISO string (seconds/ms/"Z") straight back to a datetime-local
    // input is silently rejected by the browser (resets to ""), so switch
    // the input to plain text first. Covers the create-invite form and every
    // per-row restore-expiry form; re-bound after refreshInvites() too.
    function bindExpirySubmitFix(root) {
      root.querySelectorAll('#invite-form, .expiry-picker-form').forEach(function (form) {
        if (form.dataset.expiryFixBound) return;
        form.dataset.expiryFixBound = '1';
        form.addEventListener('submit', function () {
          var input = form.querySelector('input[type="datetime-local"]');
          if (input && input.value) {
            var iso = new Date(input.value).toISOString();
            input.type = 'text';
            input.value = iso;
          }
        });
      });
    }
    bindExpirySubmitFix(document);

    // The restore-expiry popover is position:fixed (to escape the table
    // wrapper's overflow-x:auto clipping — see .restore-expiry-panel), so
    // its top/left have to be computed from the <summary> button's actual
    // position on open, clamped to stay inside the viewport. Also closes
    // any other open popover and closes on an outside click.
    function positionRestorePanel(details) {
      var summary = details.querySelector('summary');
      var panel = details.querySelector('.restore-expiry-panel');
      if (!summary || !panel) return;
      var rect = summary.getBoundingClientRect();
      var panelWidth = panel.offsetWidth || 240;
      var left = Math.min(rect.right - panelWidth, window.innerWidth - panelWidth - 8);
      left = Math.max(8, left);
      var top = Math.min(rect.bottom + 6, window.innerHeight - panel.offsetHeight - 8);
      panel.style.left = left + 'px';
      panel.style.top = top + 'px';
    }
    function bindRestorePanels(root) {
      root.querySelectorAll('details.restore-expiry').forEach(function (details) {
        if (details.dataset.bound) return;
        details.dataset.bound = '1';
        details.addEventListener('toggle', function () {
          if (details.open) {
            document.querySelectorAll('details.restore-expiry[open]').forEach(function (other) {
              if (other !== details) other.open = false;
            });
            positionRestorePanel(details);
          }
        });
      });
    }
    bindRestorePanels(document);
    document.addEventListener('click', function (e) {
      document.querySelectorAll('details.restore-expiry[open]').forEach(function (details) {
        if (!details.contains(e.target)) details.open = false;
      });
    });
