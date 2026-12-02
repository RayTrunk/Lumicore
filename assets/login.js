// Anmeldeseite der Verwaltung. Sie ersetzt das Anmeldefenster des Browsers.
// Dasselbe Skript bedient die Einrichtungsseite, die ein anderes Gerät sieht,
// solange kein Admin-Passwort festgelegt ist.
(() => {
  const { t, translate } = window.I18N;
  window.I18N.apply(document);

  const form = document.querySelector('form');
  const setup = form.id === 'setup-form';
  const password = form.elements.password;
  const fields = setup ? [form.elements.code, password] : [password];
  const error = document.getElementById('login-error');
  const submit = form.querySelector('[type="submit"]');

  function show(message, field) {
    error.textContent = message;
    error.hidden = !message;
    for (const each of fields) each.removeAttribute('aria-invalid');
    if (message && field) field.setAttribute('aria-invalid', 'true');
  }

  for (const field of fields) field.addEventListener('input', () => show(''));

  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    const empty = fields.find((field) => !field.value.trim());
    if (empty) {
      show(t('Bitte dieses Feld ausfüllen.'), empty);
      empty.focus();
      return;
    }
    submit.disabled = true;
    // Ein falscher Code oder ein falsches Passwort betrifft das erste Feld, alles andere das Passwort.
    let wrong = password;
    try {
      const response = await fetch(setup ? '/api/setup-password' : '/api/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(setup ? { code: form.elements.code.value, password: password.value } : { password: password.value }),
      });
      if (response.ok) {
        // Dieselbe Adresse liefert jetzt die Verwaltung.
        location.reload();
        return;
      }
      if (response.status === 409) {
        // Inzwischen hat jemand ein Passwort festgelegt: Jetzt gilt die Anmeldeseite.
        location.reload();
        return;
      }
      if (response.status === 401) wrong = fields[0];
      const data = await response.json().catch(() => null);
      show(translate(data?.error) || t('Anmeldung fehlgeschlagen (HTTP {0})', response.status), wrong);
    } catch {
      show(t('Der Server ist nicht erreichbar.'), wrong);
    }
    submit.disabled = false;
    wrong.select();
  });
})();
