const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const test = require('node:test');

const script = fs.readFileSync(require('node:path').join(__dirname, '../ui/app.js'), 'utf8');

function setup({ source = '/docs/photo.png', destination = '/docs/photo-converted.webp', fail = '' } = {}) {
  const element = () => ({
    dataset: {}, classList: { toggle() {} },
    addEventListener(name, handler) { this[name] = handler; },
  });
  const elements = new Map();
  const getElementById = (id) => {
    if (!elements.has(id)) elements.set(id, element());
    return elements.get(id);
  };
  getElementById('quality').value = '90';
  let selected = 'webp';
  let drag;
  const calls = [];
  const context = {
    window: { __TAURI__: {
      core: { async invoke(command, args) {
        calls.push({ command, args });
        switch (command) {
          case 'plugin:dialog|open': return source;
          case 'plugin:dialog|save': return destination;
          case 'convert_image': if (fail) throw new Error(fail); return;
          default: throw new Error(`Unexpected command: ${command}`);
        }
      } },
      window: { getCurrentWindow: () => ({ async onDragDropEvent(handler) { drag = handler; } }) },
    } },
    document: { getElementById, querySelector(selector) {
      if (selector.endsWith(':checked')) return { value: selected };
      const value = selector.match(/value="(\w+)"/)[1];
      return { set checked(flag) { if (flag) selected = value; } };
    } },
  };
  vm.runInNewContext(script, context);
  return { get: getElementById, calls, selectOutput: (format) => { selected = format; }, drop: (paths) => drag({ payload: { type: 'drop', paths } }) };
}

test('picks a source, suggests a new filename, and requests a conversion', async () => {
  const { get, calls } = setup();
  assert.equal(get('save').disabled, true);
  await get('pick').click();
  assert.equal(get('source-name').textContent, 'photo.png');
  assert.equal(get('save').disabled, false);
  await get('save').click();
  assert.equal(calls[1].args.options.defaultPath, 'photo-converted.webp');
  assert.equal(calls[2].command, 'convert_image');
  assert.deepEqual({ ...calls[2].args }, {
    input: '/docs/photo.png', output: '/docs/photo-converted.webp', format: 'webp', quality: 90,
  });
  assert.equal(get('status').dataset.kind, 'success');
});

test('chooses PNG by default for a dropped WebP and rejects multiple drops', async () => {
  const { get, calls, drop } = setup({ destination: '/docs/image-converted.png' });
  drop(['/docs/image.webp']);
  drop(['/docs/one.png', '/docs/two.png']);
  assert.equal(get('source-name').textContent, 'image.webp');
  assert.equal(get('status').dataset.kind, 'error');
  await get('save').click();
  assert.equal(calls[1].args.format, 'png');
});

test('does not convert when a picker is cancelled or the extension is wrong', async () => {
  const cancelled = setup({ destination: null });
  const wrongExt = setup({ destination: '/docs/new.png' });
  for (const { get, calls } of [cancelled, wrongExt]) {
    await get('pick').click();
    await get('save').click();
    assert.equal(calls.length, 2);
    assert.equal(get('save').disabled, false);
  }
  assert.equal(wrongExt.get('status').dataset.kind, 'error');
});

test('shows the conversion error and allows retry', async () => {
  const { get } = setup({ fail: 'Could not open the source image' });
  await get('pick').click();
  await get('save').click();
  assert.equal(get('save').disabled, false);
  assert.match(get('status').textContent, /Could not open the source image/);
  assert.equal(get('status').dataset.kind, 'error');
});

test('lists the new input types and passes BMP and TIFF outputs to Rust', async () => {
  for (const [format, ext] of [['bmp', 'bmp'], ['tiff', 'tif']]) {
    const { get, calls, selectOutput } = setup({ source: '/docs/source.GIF', destination: `/docs/converted.${ext}` });
    await get('pick').click();
    const extensions = calls[0].args.options.filters[0].extensions;
    for (const supported of ['bmp', 'tif', 'tiff', 'gif']) assert.ok(extensions.includes(supported));
    selectOutput(format);
    await get('save').click();
    assert.equal(calls[1].args.options.defaultPath, `source-converted.${format}`);
    assert.equal(calls[2].args.format, format);
    assert.equal(get('status').dataset.kind, 'success');
  }
});
