// Generates assets/nonet.ico, PNGs and the wordmark from the logo geometry.
// Run: node tools/make-icons.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { Resvg } from '@resvg/resvg-js';
import opentype from 'opentype.js';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const assets = path.join(root, 'assets');
fs.mkdirSync(assets, { recursive: true });

const INK = '#18181A', PAPER = '#ECEAE4', VIOLET = '#B9A6FF';
const f = (n) => Math.round(n * 10) / 10;

function pt(r, deg) {
  const a = (deg * Math.PI) / 180;
  return [100 + r * Math.sin(a), 100 - r * Math.cos(a)];
}

function wedge(centerDeg, outer, inner, half = 19.5) {
  const [x1, y1] = pt(outer, centerDeg - half);
  const [x2, y2] = pt(outer, centerDeg + half);
  const [x3, y3] = pt(inner, centerDeg + half);
  const [x4, y4] = pt(inner, centerDeg - half);
  return `M${f(x1)} ${f(y1)}A${outer} ${outer} 0 0 1 ${f(x2)} ${f(y2)}L${f(x3)} ${f(y3)}A${inner} ${inner} 0 0 0 ${f(x4)} ${f(y4)}Z`;
}

export function logoSvg({ inner = 38, dot = 22, bg = true } = {}) {
  const white = [0, 90, 135, 180, 225, 270, 315].map((d) => `<path d="${wedge(d, 70, inner)}"/>`).join('');
  const violet = `<path fill="${VIOLET}" transform="translate(7.8 -7.8)" d="${wedge(45, 70, inner)}"/>`;
  const rect = bg ? `<rect width="200" height="200" rx="46" fill="${INK}"/>` : '';
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200">${rect}<g fill="${PAPER}">${white}<circle cx="100" cy="100" r="${dot}"/></g>${violet}</svg>`;
}

// The checked-in logo is the approved SVG, so write it verbatim.
const approved = fs.readFileSync(path.join(assets, 'nonet.svg'), 'utf8');
const thick = logoSvg({ inner: 34, dot: 20 });
fs.writeFileSync(path.join(assets, 'nonet-small.svg'), thick);

function png(svg, size) {
  return new Resvg(svg, { fitTo: { mode: 'width', value: size } }).render().asPng();
}

const sizes = [16, 24, 32, 48, 64, 128, 256];
const entries = sizes.map((s) => ({ s, data: png(s <= 32 ? thick : approved, s) }));

// ICO with PNG compressed entries (supported since Vista).
const header = Buffer.alloc(6);
header.writeUInt16LE(0, 0); header.writeUInt16LE(1, 2); header.writeUInt16LE(entries.length, 4);
let offset = 6 + entries.length * 16;
const dir = Buffer.alloc(entries.length * 16);
entries.forEach((e, i) => {
  const o = i * 16;
  dir.writeUInt8(e.s >= 256 ? 0 : e.s, o); dir.writeUInt8(e.s >= 256 ? 0 : e.s, o + 1);
  dir.writeUInt8(0, o + 2); dir.writeUInt8(0, o + 3);
  dir.writeUInt16LE(1, o + 4); dir.writeUInt16LE(32, o + 6);
  dir.writeUInt32LE(e.data.length, o + 8); dir.writeUInt32LE(offset, o + 12);
  offset += e.data.length;
});
fs.writeFileSync(path.join(assets, 'nonet.ico'), Buffer.concat([header, dir, ...entries.map((e) => e.data)]));
fs.writeFileSync(path.join(assets, 'nonet-256.png'), entries.at(-1).data);
fs.writeFileSync(path.join(assets, 'nonet-512.png'), png(approved, 512));

// Wordmark: "Nonet" in Gabarito Bold, converted to outlines so it renders anywhere.
const font = opentype.loadSync(path.join(root, 'tools', 'fonts', 'Gabarito-Bold.ttf'));
function wordmark(color, size = 120) {
  const p = font.getPath('Nonet', 0, 0, size);
  const b = p.getBoundingBox();
  const w = Math.ceil(b.x2 - b.x1), h = Math.ceil(b.y2 - b.y1);
  const d = font.getPath('Nonet', -b.x1, -b.y1, size).toPathData(2);
  return { w, h, d, color };
}

function lockup(textColor, name) {
  const wm = wordmark(textColor, 120);
  const icon = 128, gap = 28, pad = 8;
  const W = pad * 2 + icon + gap + wm.w, H = pad * 2 + icon;
  const ty = pad + (icon - wm.h) / 2;
  const logoInner = logoSvg().replace(/^<svg[^>]*>/, '').replace(/<\/svg>$/, '');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}"><g transform="translate(${pad} ${pad}) scale(${icon / 200})">${logoInner}</g><path transform="translate(${pad + icon + gap} ${f(ty)})" fill="${textColor}" d="${wm.d}"/></svg>`;
  fs.writeFileSync(path.join(assets, name), svg);
}
lockup('#18181A', 'nonet-wordmark-light.svg');
lockup('#ECEAE4', 'nonet-wordmark-dark.svg');

// Social card for the README and link previews.
const card = (() => {
  const wm = wordmark('#ECEAE4', 150);
  const logoInner = logoSvg().replace(/^<svg[^>]*>/, '').replace(/<\/svg>$/, '');
  const W = 1280, H = 640;
  const sub = font.getPath('Hold 0, type a code, release.', 0, 0, 40);
  const sb = sub.getBoundingBox();
  const subD = font.getPath('Hold 0, type a code, release.', 0, 0, 40).toPathData(2);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}"><rect width="${W}" height="${H}" fill="#18181A"/><g transform="translate(120 190) scale(1.3)">${logoInner}</g><g transform="translate(450 ${H / 2 - 40})"><path transform="translate(0 ${f(wm.h)})" fill="#ECEAE4" d="${font.getPath('Nonet', 0, 0, 150).toPathData(2)}"/></g><path transform="translate(450 ${H / 2 + 140})" fill="#B9A6FF" d="${subD}"/></svg>`;
})();
fs.writeFileSync(path.join(assets, 'social-card.svg'), card);
fs.writeFileSync(path.join(assets, 'social-card.png'), png(card, 1280));
console.log('icons ok:', entries.map((e) => `${e.s}px ${e.data.length}b`).join(', '));
