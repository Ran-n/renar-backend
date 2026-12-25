(() => {
  const out = document.querySelector('.pair-countdown');
  const end = Date.now() + 5 * 60 * 1000;
  const tick = () => {
    const left = Math.max(0, Math.round((end - Date.now()) / 1000));
    out.textContent = left ? 'Expires in ' + Math.floor(left / 60) + ':' + String(left % 60).padStart(2, '0')
      : 'Expired: go back and pair again.';
    if (left) setTimeout(tick, 1000);
  };
  tick();
})();
