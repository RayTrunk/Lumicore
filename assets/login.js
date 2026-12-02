// Anmeldeseite der Verwaltung. Sie ersetzt das Anmeldefenster des Browsers.
(() => {
  const { t, translate } = window.I18N;
  window.I18N.apply(document);

  const form = document.getElementById('login-form');
  const input = form.elements.password;
  const error = document.getElementById('login-error');
  const submit = form.querySelector('[type="submit"]');

  function show(message) {
    error.textContent = message;
    error.hidden = !message;
    if (message) input.setAttribute('aria-invalid', 'true');
    else input.removeAttribute('aria-invalid');
  }

  input.addEventListener('input', () => show(''));

  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (!input.value) {
      show(t('Bitte dieses Feld ausfüllen.'));
      input.focus();
      return;
    }
    submit.disabled = true;
    try {
      const response = await fetch('/api/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ password: input.value }),
      });
      if (response.ok) {
        // Dieselbe Adresse liefert jetzt die Verwaltung.
        location.reload();
        return;
      }
      const data = await response.json().catch(() => null);
      show(translate(data?.error) || t('Anmeldung fehlgeschlagen (HTTP {0})', response.status));
    } catch {
      show(t('Der Server ist nicht erreichbar.'));
    }
    submit.disabled = false;
    input.select();
  });
})();
