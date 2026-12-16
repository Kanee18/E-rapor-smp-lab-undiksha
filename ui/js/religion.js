import { h, autoGrow } from './dom.js';

const suggestions = ['Islam', 'Kristen', 'Katolik', 'Hindu', 'Buddha', 'Khonghucu', 'Kepercayaan'];

function religionOptions(students, indicators = {}) {
  return [...new Set([...suggestions, ...students.map((s) => s.religion).filter(Boolean), ...Object.keys(indicators)])];
}

export function subjectIndicatorEditor(subject, students, row, markDirty) {
  const field = h('div');
  const editor = h('div', {}, field);
  const indicators = Object.assign(Object.create(null), subject.religion_indicators);
  let scope;
  let religion = '';

  function showText() {
    const text = religion ? indicators[religion] : subject.indicator;
    const input = autoGrow(h('textarea', {
      rows: 1, 'aria-label': 'Indikator', value: text ?? '',
      placeholder: religion ? subject.indicator || 'Tulis indikator untuk siswa ' + religion : '',
      oninput: () => {
        if (religion) {
          if (input.value.trim()) indicators[religion] = input.value;
          else delete indicators[religion];
          subject.religion_indicators = indicators;
        } else {
          subject.indicator = input.value;
        }
        markDirty();
      },
    }));
    field.replaceChildren(input);
  }

  function updateScope() {
    const subjectLabel = [subject.name, subject.source_key].join(' ');
    const isReligion = /\b(agama|religion|religious|pai(?:bp)?|pah(?:bp)?|kepercayaan)\b/i.test(subjectLabel);
    const needsScope = isReligion || Object.keys(indicators).length > 0;
    if (needsScope === Boolean(scope) && field.firstChild) return;
    religion = '';
    scope?.remove();
    scope = needsScope ? h('label', { class: 'field' },
      h('span', { class: 'lbl' }, 'Berlaku untuk'),
      h('select', { onchange: (e) => { religion = e.target.value; showText(); } },
        h('option', { value: '' }, 'Semua siswa'),
        religionOptions(students, indicators).map((r) => h('option', { value: r }, r)))) : null;
    if (scope) editor.prepend(scope);
    showText();
  }

  row.addEventListener('input', (e) => { if (!editor.contains(e.target)) updateScope(); });
  updateScope();
  return editor;
}

export function religionList(students) {
  return h('datalist', { id: 'religion-options' },
    religionOptions(students).map((value) => h('option', { value })));
}
