(() => {
  const codes = [...document.querySelectorAll('.rc-codes li span:last-child')].map(s => s.textContent);
  const text = 'renar admin recovery codes\nEach one signs you in once.\n\n'
    + codes.map((c, i) => (i + 1) + '. ' + c).join('\n') + '\n';
  const status = document.querySelector('.rc-status');
  const say = (msg) => { status.textContent = msg; };
  document.getElementById('rc-copy').addEventListener('click', async () => {
    try { await navigator.clipboard.writeText(text); say('Copied all ' + codes.length + ' codes.'); }
    catch (e) { say('Copy failed: select the codes and copy them by hand.'); }
  });
  document.getElementById('rc-download')?.addEventListener('click', () => {
    const link = document.createElement('a');
    link.href = URL.createObjectURL(new Blob([text], {type: 'text/plain'}));
    link.download = 'renar-recovery-codes.txt';
    link.click();
    URL.revokeObjectURL(link.href);
    say('Saved renar-recovery-codes.txt.');
  });
  document.getElementById('rc-print')?.addEventListener('click', () => window.print());
})();
