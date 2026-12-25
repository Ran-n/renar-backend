
    (function () {
      var card = document.getElementById('server');
      var root = card.getAttribute('data-root');
      var btn = document.getElementById('update-btn');
      var busy = document.getElementById('updating');
      var msg = document.getElementById('updating-msg');
      var check = document.getElementById('check-btn');
      var checkedAt = document.getElementById('checked-at');
      if (checkedAt) {  // show the check time in the viewer's own time zone
        var t = new Date(checkedAt.getAttribute('datetime'));
        if (!isNaN(t)) {
          checkedAt.title = checkedAt.textContent;
          checkedAt.textContent = t.toLocaleString();
        }
      }
      check.addEventListener('click', function () {  // every page load re-checks
        check.disabled = true;
        btn.disabled = true;
        check.textContent = 'Checking…';
        window.location.reload();
      });
      function poll(startedAt) {
        if (Date.now() - startedAt > 1800000) {
          busy.querySelector('.update-spinner').style.display = 'none';
          msg.textContent = "The update didn't end in 30 minutes; look at its log on the server.";
          return;
        }
        fetch(root + '/update/status', {cache: 'no-store', credentials: 'same-origin'})
          .then(function (r) { return r.ok ? r.json() : null; })
          .then(function (s) {
            if (s && !s.running) { window.location.reload(); return; }
            setTimeout(function () { poll(startedAt); }, 2000);
          })
          .catch(function () { setTimeout(function () { poll(startedAt); }, 2000); });  // restarting
      }
      if (busy.classList.contains('on')) { poll(Date.now()); }
      btn.addEventListener('click', function () {
        if (!confirm('Update and restart the server? Connected apps reconnect automatically.')) return;
        btn.disabled = true;
        fetch(root + '/update', {method: 'POST', credentials: 'same-origin'})
          .then(function (r) {
            if (r.status === 202) {
              busy.classList.add('on');
              msg.textContent = "Updating… the server restarts; this page refreshes when it's done.";
              poll(Date.now());
            } else {
              return r.json().then(function (body) {
                alert(body.detail || ('Update refused (HTTP ' + r.status + ')'));
                window.location.reload();
              });
            }
          })
          .catch(function (e) { alert('Update request failed: ' + e); btn.disabled = false; });
      });
    })();
  
