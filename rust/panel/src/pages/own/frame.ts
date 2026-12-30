// A module's screen is code an agent wrote, so it runs in a frame of its own: no access to the
// panel, its cookie or the network; it only asks the panel to run its module's functions.

const COLOURS = ['background', 'foreground', 'surface', 'surface-muted', 'muted-foreground', 'primary', 'primary-foreground', 'primary-hover', 'border', 'border-strong', 'danger', 'danger-subtle', 'success', 'success-subtle', 'warning', 'warning-subtle', 'ring'];
const POLICY = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:";

// The Turkish class names stay: modules already running use them.
const LOOK = `
*{box-sizing:border-box}body{margin:0;padding:2px;background:transparent;color:var(--foreground);font:14px/1.5 'IBM Plex Sans',system-ui,-apple-system,'Segoe UI',sans-serif;overflow-wrap:anywhere}
h1,h2,h3{margin:0 0 12px;font-size:16px;font-weight:600;line-height:1.4}h3{font-size:14px}p{margin:0 0 12px}a{color:var(--primary)}
button{min-height:36px;padding:0 16px;border:1px solid var(--primary);border-radius:8px;background:var(--primary);color:var(--primary-foreground);font:inherit;font-weight:500;cursor:pointer}
button:hover{background:var(--primary-hover)}button:disabled{opacity:.5;cursor:default}
button.secondary,button.ikincil{background:var(--surface);color:var(--foreground);border-color:var(--border-strong)}button.secondary:hover,button.ikincil:hover{background:var(--surface-muted)}
input,select,textarea{min-height:36px;max-width:100%;padding:6px 12px;border:1px solid var(--border-strong);border-radius:8px;background:var(--surface);color:inherit;font:inherit}
input[type=checkbox],input[type=radio]{min-height:0;accent-color:var(--primary)}
:focus-visible{outline:2px solid var(--ring);outline-offset:1px}
table{width:100%;border-collapse:collapse}th,td{padding:10px 12px;border-bottom:1px solid var(--border);text-align:start;vertical-align:top}th{color:var(--muted-foreground);font-size:12px;font-weight:500}
.card,.kart{margin:0 0 12px;padding:16px;border:1px solid var(--border);border-radius:8px;background:var(--surface)}
.row,.satir{display:flex;flex-wrap:wrap;align-items:center;gap:8px}.row+.row,.satir+.satir{margin-top:8px}label{display:inline-block}
.muted,.soluk{color:var(--muted-foreground)}.error,.hata{color:var(--danger)}.good,.iyi{color:var(--success)}
#jeeta-error{margin:0 0 12px;padding:10px 12px;border-radius:8px;background:var(--danger-subtle);color:var(--danger)}`;

const BRIDGE = `(()=>{const asked=new Map();let last=0;
const say=(m)=>parent.postMessage(m,'*');
const show=(e)=>{let b=document.getElementById('jeeta-error');if(!b){b=document.createElement('div');b.id='jeeta-error';b.setAttribute('role','alert');document.body.prepend(b)}b.textContent=String((e&&e.message)||e)};
window.jeeta={call:(fn,input)=>new Promise((yes,no)=>{const id=++last;asked.set(id,[yes,no]);say({id,fn,input:input===undefined?{}:input})}),error:show,open:(path)=>say({open:String(path)})};
addEventListener('message',(e)=>{if(e.source!==parent||!e.data)return;const w=asked.get(e.data.id);if(!w)return;asked.delete(e.data.id);
if('error' in e.data)w[1](new Error(e.data.error));else{const b=document.getElementById('jeeta-error');if(b)b.remove();w[0](e.data.result)}});
addEventListener('keydown',(e)=>{if(e.key==='Escape')say({escape:true})});
addEventListener('error',(e)=>show(e.message));addEventListener('unhandledrejection',(e)=>show(e.reason));
const size=()=>say({height:Math.ceil(document.documentElement.getBoundingClientRect().height)});
addEventListener('DOMContentLoaded',()=>{new ResizeObserver(size).observe(document.body);size()})})();`;

/** The whole document of a screen, in the panel's colours. */
export function frameDocument(html: string, root: HTMLElement = document.documentElement): string {
  const style = getComputedStyle(root);
  const colours = COLOURS.map((c) => `--${c}:${style.getPropertyValue(`--${c}`).trim()}`).join(';');
  const scheme = root.classList.contains('dark') ? 'dark' : 'light';
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${POLICY}"><meta name="viewport" content="width=device-width"><style>:root{color-scheme:${scheme};${colours}}${LOOK}</style><script>${BRIDGE}</script></head><body>${html}</body></html>`;
}
