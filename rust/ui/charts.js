// Hafif SVG grafikler.
import { html, useLayoutEffect, useRef, useState } from './vendor/preact.js';
import { t } from './i18n.js';

const L = 36, R = 10, T = 10, B = 22;

function niceMax(v, integer) {
  for (const s of [...(integer ? [1, 2, 5] : [0.25, 0.5, 1, 2, 5]), 10, 25, 50, 100, 250, 500, 1000, 2500, 5000, 10000, 25000]) {
    if (s * 4 >= v) return s * 4;
  }
  return v * 1.2;
}

function useSize() {
  const ref = useRef();
  const [size, set] = useState([0, 0]);
  useLayoutEffect(() => {
    const ro = new ResizeObserver(([e]) => set([Math.round(e.contentRect.width), Math.round(e.contentRect.height)]));
    ro.observe(ref.current);
    return () => ro.disconnect();
  }, []);
  return [ref, ...size];
}

const Grid = ({ w, h, max, fmt }) => [0, 1, 2, 3, 4].map((i) => {
  const y = h - B - (i / 4) * (h - T - B);
  return html`<g key=${i}><line class="rule" x1=${L} x2=${w - R} y1=${y} y2=${y} stroke-dasharray=${i ? '4 4' : null} />
    <text x=${L - 6} y=${y + 3} text-anchor="end">${fmt((max * i) / 4)}</text></g>`;
});

const Frame = ({ box, empty, label, children, ...rest }) => html`<div class="chart" ref=${box} role="img" aria-label=${label} ...${rest}>
  ${empty ? html`<span class="muted">${t('Veri yok')}</span>` : children}</div>`;

/** points: [[x, y], …]; range: [x0, x1]; step: merdiven çizgisi */
export function LineChart({ points, range, xLabel, yLabel = (v) => `${+v.toFixed(2)}`, color = 'accent', step, min = 0, integer, label }) {
  const [box, w, h] = useSize();
  const [tip, setTip] = useState(null);
  const ok = points.length > 0 && w > 0;
  const [x0, x1] = range ?? [points[0]?.[0] ?? 0, points.at(-1)?.[0] ?? 1];
  const max = niceMax(Math.max(min, ...points.map((p) => p[1])), integer);
  const px = (x) => L + (x1 > x0 ? (x - x0) / (x1 - x0) : 1) * (w - L - R);
  const py = (y) => h - B - (y / max) * (h - T - B);
  let d = '';
  if (ok) {
    points.forEach(([x, y], i) => {
      if (i && step) d += `H${px(x)}`;
      d += `${i ? 'L' : 'M'}${px(x).toFixed(1)} ${py(y).toFixed(1)}`;
    });
  }
  const last = points.at(-1);
  const move = (e) => {
    const r = box.current.getBoundingClientRect();
    const scale = r.width / w; // arayüz ölçeği
    const at = (e.clientX - r.left) / scale;
    const x = x0 + ((at - L) / (w - L - R)) * (x1 - x0);
    const near = points.filter((p) => p[0] <= x).at(-1);
    setTip(near && x <= x1 ? { at, text: `${xLabel(x)}  ·  ${yLabel(near[1])}` } : null);
  };
  return html`<${Frame} box=${box} empty=${!points.length} label=${label} onPointerMove=${move} onPointerLeave=${() => setTip(null)}>
    ${ok && html`<svg width=${w} height=${h} class="c-${color}">
      <${Grid} ...${{ w, h, max, fmt: yLabel }} />
      ${[0, 1, 2, 3, 4].map((i) => html`<text key=${i} x=${L + ((w - L - R) * i) / 4} y=${h - 6} text-anchor=${['start', 'middle', 'middle', 'middle', 'end'][i]}>${xLabel(x0 + ((x1 - x0) * i) / 4)}</text>`)}
      <path class="fill" d="${d}L${px(last[0])} ${h - B}L${px(points[0][0])} ${h - B}Z" /><path class="line" d=${d} />
      <circle cx=${px(last[0])} cy=${py(last[1])} r="3" />
      ${tip && html`<line class="cursor" x1=${tip.at} x2=${tip.at} y1=${T} y2=${h - B} />`}</svg>
      ${tip && html`<output style=${{ left: `${Math.min(Math.max(tip.at, 70), w - 70)}px` }}>${tip.text}</output>`}`}
  </${Frame}>`;
}

/** bars: [{label, value, tip}], mark: vurgulanan sıra, every: kaçta bir etiket */
export function BarChart({ bars, mark, every = 1, color = 'info', label }) {
  const [box, w, h] = useSize();
  const max = niceMax(Math.max(...bars.map((b) => b.value), 0), true);
  const slot = (w - L - R) / bars.length;
  return html`<${Frame} box=${box} empty=${!bars.some((b) => b.value)} label=${label}>
    ${w > 0 && html`<svg width=${w} height=${h} class="c-${color}"><${Grid} ...${{ w, h, max, fmt: (v) => `${v}` }} />
      ${bars.map((b, i) => {
        const bh = (b.value / max) * (h - T - B);
        return html`<g key=${i}><rect class=${i === mark ? 'bar' : 'bar dim'} x=${L + i * slot + slot * 0.19} y=${h - B - bh} width=${Math.max(2, slot * 0.62)} height=${bh} rx="3" />
          <rect class="hit" x=${L + i * slot} y=${T} width=${slot} height=${h - T - B}><title>${b.tip}</title></rect>
          ${i % every === 0 && html`<text x=${L + (i + 0.5) * slot} y=${h - 6} text-anchor="middle">${b.label}</text>`}</g>`;
      })}</svg>`}
  </${Frame}>`;
}
