// Arcade — Mon PC, optimisation par jeu et réglages dans les jeux
const TIER_TXT = {
  low: ['Configuration modeste', 'Arcade conseille des réglages orientés performance.'],
  mid: ['Bonne configuration', 'Arcade conseille des réglages équilibrés.'],
  high: ['Grosse configuration', 'Tu peux viser la qualité.']
};
const TIER_PRESET = { low: 'perf', mid: 'balanced', high: 'quality' };

function pcPanel() {
  const box = h('div', { class: 'pc-info' }, h('small', { text: 'Analyse du PC…' }));
  api.pcInfo().then((i) => {
    if (!i || !i.ok) { box.replaceChildren(h('small', { text: 'Analyse impossible sur ce système.' })); return; }
    const row = (k, v) => h('div', { class: 'pc-row' }, h('span', { class: 'pc-k', text: k }), h('span', { class: 'pc-v', text: v }));
    const t = TIER_TXT[i.tier] || TIER_TXT.mid;
    box.replaceChildren(
      row('Processeur', (i.cpu || '?') + ' · ' + i.cores + ' cœurs / ' + i.threads + ' threads'),
      row('Mémoire', i.ramGb + ' Go'),
      row('Carte graphique', (i.gpus && i.gpus.length ? i.gpus.join(' + ') : 'Non détectée')),
      row('Niveau estimé', t[0]),
      h('div', { class: 'pc-row' }, h('span', { class: 'pc-k' }), h('small', { text: t[1] })));
  }).catch(() => box.replaceChildren(h('small', { text: 'Analyse impossible.' })));
  return h('div', { class: 'set-group' },
    h('h2', { text: 'Mon PC et performances' }),
    h('div', { class: 'setting stack' }, box),
    h('div', { class: 'setting' }, h('div', { class: 'setting-text' }, h('b', { text: 'Optimiser un jeu' }),
      h('small', { text: 'Dans la fiche d\'un jeu (Modifier), coche « Optimiser pour les performances » : carte graphique dédiée, plan d\'alimentation performances et priorité élevée pendant la partie. Tout est remis comme avant quand le jeu se ferme. Le gain est souvent modeste, il dépend du PC.' }))));
}

async function openGameCfg(g) {
  const body = h('div', { class: 'modal-body' }, h('small', { text: 'Lecture des réglages…' }));
  const foot = h('div', { class: 'modal-foot' }, h('button', { class: 'btn ghost', text: 'Fermer', onClick: closeModal }));
  openModal(h('div', { class: 'modal' },
    h('h3', { text: 'Réglages du jeu' }),
    h('div', { class: 'modal-sub', text: g.name }),
    body, foot));
  let preset = null, info = null;
  const render = (r) => {
    foot.replaceChildren(h('button', { class: 'btn ghost', text: 'Fermer', onClick: closeModal }));
    if (!r.supported) {
      body.replaceChildren(h('p', { class: 'cfg-note', text: 'Arcade sait lire et régler seulement certains jeux (pour l\'instant : Minecraft Java et Fortnite). Pour les autres, l\'option « Optimiser pour les performances » de la fiche du jeu reste disponible.' }));
      return;
    }
    if (!r.found) {
      body.replaceChildren(h('p', { class: 'cfg-note', text: 'Fichier de réglages de ' + r.game + ' introuvable. Lance le jeu une fois pour qu\'il le crée, puis reviens ici.' }));
      return;
    }
    const tier = r.tier || 'mid';
    if (!preset) preset = TIER_PRESET[tier] || 'balanced';
    const seg = h('div', { class: 'seg' });
    [['perf', 'Performance'], ['balanced', 'Équilibré'], ['quality', 'Qualité']].forEach(([k, label]) => {
      const b = h('button', { class: 'seg-b' + (k === preset ? ' on' : ''), text: label, 'data-snd': 'none', onClick: async () => { preset = k; await refresh(); } });
      seg.append(b);
    });
    const diffs = r.items.filter((x) => x.diff);
    const list = h('div', { class: 'cfg-list' }, ...r.items.map((x) => h('div', { class: 'cfg-row' + (x.diff ? ' diff' : '') },
      h('span', { class: 'cfg-l', text: x.label }),
      h('span', { class: 'cfg-v', text: x.diff ? x.cur + '  →  ' + x.rec : x.cur }))));
    body.replaceChildren(
      h('p', { class: 'cfg-note', text: r.game + ' : ferme le jeu avant d\'appliquer. Arcade garde une sauvegarde de tes réglages d\'origine et tu peux les restaurer.' }),
      seg, list,
      h('p', { class: 'cfg-note dim', text: diffs.length ? diffs.length + ' réglage(s) seront modifiés.' : 'Rien à changer : ce préréglage est déjà appliqué.' }));
    const apply = h('button', { class: 'btn primary', text: 'Appliquer', 'data-snd': 'none', onClick: async () => {
      apply.disabled = true;
      try {
        const a = await api.gameCfg(g.id, 'apply', preset);
        if (!a.ok) toast(a.error || 'Impossible.', 'error');
        else { Sound.play('success'); toast(a.applied ? a.applied + ' réglage(s) appliqué(s).' : 'Déjà à jour.', 'ok'); await refresh(); }
      } catch (e) { toast(e.message || String(e), 'error'); }
      apply.disabled = false;
    } });
    if (!diffs.length) apply.disabled = true;
    foot.replaceChildren(...[
      r.hasBackup ? h('button', { class: 'btn ghost', text: 'Restaurer mes réglages', 'data-snd': 'none', onClick: async () => {
        try {
          const a = await api.gameCfg(g.id, 'restore', preset);
          if (!a.ok) toast(a.error || 'Impossible.', 'error'); else { toast('Réglages d\'origine restaurés.', 'ok'); await refresh(); }
        } catch (e) { toast(e.message || String(e), 'error'); }
      } }) : null,
      h('button', { class: 'btn ghost', text: 'Fermer', onClick: closeModal }), apply].filter(Boolean));
  };
  const refresh = async () => {
    try { info = await api.gameCfg(g.id, 'read', preset || ''); render(info); }
    catch (e) { body.replaceChildren(h('p', { class: 'cfg-note', text: e.message || String(e) })); }
  };
  await refresh();
}
