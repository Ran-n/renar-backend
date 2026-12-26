    // Tag input: pills for each existing entry plus a bare text field in the
    // same bordered box; Enter/comma commits the typed value as a new pill,
    // Backspace on an empty field drops the last pill. The hidden input
    // (what the form actually submits) is kept in sync as a comma-separated
    // list on every add/remove, same shape the backend already parses.
    // Shared by every tag-style field on this page (exempt IPs, Turnstile
    // dev hostnames) — one binding per field, same behavior everywhere.
    function bindTagInput(prefix) {
      var container = document.getElementById(prefix + '_tags');
      var hidden = document.getElementById(prefix);
      var input = document.getElementById(prefix + '_input');

      function syncHidden() {
        var values = Array.from(container.querySelectorAll('.tag-pill')).map(function (p) {
          return p.dataset.value;
        });
        hidden.value = values.join(', ');
      }

      function bindRemove(btn) {
        btn.addEventListener('click', function () {
          btn.closest('.tag-pill').remove();
          syncHidden();
        });
      }
      container.querySelectorAll('.tag-remove').forEach(bindRemove);

      function addPill(value) {
        value = value.trim();
        if (!value) return;
        var dup = Array.from(container.querySelectorAll('.tag-pill'))
          .some(function (p) { return p.dataset.value === value; });
        if (dup) return;
        var pill = document.createElement('span');
        pill.className = 'tag-pill';
        pill.dataset.value = value;
        pill.appendChild(document.createTextNode(value));
        var rm = document.createElement('button');
        rm.type = 'button';
        rm.className = 'tag-remove';
        rm.setAttribute('aria-label', 'Remove ' + value);
        rm.textContent = '×';
        bindRemove(rm);
        pill.appendChild(rm);
        container.insertBefore(pill, input);
        syncHidden();
      }

      input.addEventListener('keydown', function (e) {
        if (e.key === 'Enter' || e.key === ',') {
          e.preventDefault();
          addPill(input.value);
          input.value = '';
        } else if (e.key === 'Backspace' && !input.value) {
          var pills = container.querySelectorAll('.tag-pill');
          if (pills.length) {
            pills[pills.length - 1].remove();
            syncHidden();
          }
        }
      });
      input.addEventListener('blur', function () {
        if (input.value.trim()) {
          addPill(input.value);
          input.value = '';
        }
      });
      container.addEventListener('click', function (e) {
        if (e.target === container) input.focus();
      });
    }

    // Turning e-mail confirmation off confirms every account at once and
    // can't be undone: ask first. A refused save shows the box as it was
    // left, so the page says that this is still to be asked.
    var confirmationToggle = document.getElementById('email_confirmation_enabled');
    document.getElementById('settings-form').addEventListener('submit', function (e) {
      if ((confirmationToggle.defaultChecked || this.dataset.confirming) && !confirmationToggle.checked
          && !confirm('Turn e-mail confirmation off? Every unconfirmed account becomes confirmed now, for good.')) {
        e.preventDefault();
      }
    });

    bindTagInput('exempt_ips');
    bindTagInput('turnstile_dev_hostnames');
