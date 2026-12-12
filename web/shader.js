const MAX_FPS = 90;
const FALLBACK_MAX_FPS = 60;
const PIXEL_SIZE = 3;
const REDUCED_MOTION = '(prefers-reduced-motion: reduce)';

const vertexSource = `#version 300 es
in vec2 position;
void main() {
  gl_Position = vec4(position, 0.0, 1.0);
}`;

const fragmentSource = `#version 300 es
precision highp float;
uniform vec2 resolution;
uniform float time;
uniform float pixelSize;
uniform vec3 accent;
out vec4 color;

float hash(vec2 p) {
  p = fract(p * vec2(123.34, 345.45));
  p += dot(p, p + 34.345);
  return fract(p.x * p.y);
}

float noise(vec2 p) {
  vec2 cell = floor(p);
  vec2 local = fract(p);
  vec2 smoothLocal = local * local * (3.0 - 2.0 * local);
  float a = hash(cell);
  float b = hash(cell + vec2(1.0, 0.0));
  float c = hash(cell + vec2(0.0, 1.0));
  float d = hash(cell + vec2(1.0, 1.0));
  return mix(mix(a, b, smoothLocal.x), mix(c, d, smoothLocal.x), smoothLocal.y);
}

void main() {
  vec2 point = floor(gl_FragCoord.xy / pixelSize);
  vec2 uv = gl_FragCoord.xy / resolution;
  float drift = time * 0.09;
  float sweepPosition = fract(drift);
  float diagonal = uv.x * 0.56 + uv.y * 0.72;
  float sweepDistance = abs(fract(diagonal - sweepPosition + 0.5) - 0.5);
  float sweep = exp(-sweepDistance * 18.0);
  float field = noise(point * 0.035 + vec2(-drift * 2.1, drift * 0.35));
  float grain = hash(point + floor(time * 1.7));
  float bands = sin((uv.y * 7.0 + uv.x * 3.0 - drift * 3.4) * 6.2831853) * 0.5 + 0.5;
  float energy = clamp(0.075 + sweep * 0.36 + field * 0.16 + bands * 0.10 + grain * 0.08, 0.04, 0.78);
  float level = 0.40 + floor(energy * 6.0) / 6.0 * 0.58;
  color = vec4(accent * level, 1.0);
}`;

function parseHex(value) {
  const hex = value.replace('#', '');
  return [0, 2, 4].map((index) => Number.parseInt(hex.slice(index, index + 2), 16) / 255);
}

function createShader(gl, type, source) {
  const shader = gl.createShader(type);
  if (!shader) throw new Error('Unable to create the pixel shader.');
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    const error = gl.getShaderInfoLog(shader) || 'Pixel shader compilation failed.';
    gl.deleteShader(shader);
    throw new Error(error);
  }
  return shader;
}

function createProgram(gl) {
  const vertex = createShader(gl, gl.VERTEX_SHADER, vertexSource);
  const fragment = createShader(gl, gl.FRAGMENT_SHADER, fragmentSource);
  const program = gl.createProgram();
  if (!program) throw new Error('Unable to create the shader program.');
  gl.attachShader(program, vertex);
  gl.attachShader(program, fragment);
  gl.bindAttribLocation(program, 0, 'position');
  gl.linkProgram(program);
  gl.deleteShader(vertex);
  gl.deleteShader(fragment);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    const error = gl.getProgramInfoLog(program) || 'Pixel shader linking failed.';
    gl.deleteProgram(program);
    throw new Error(error);
  }
  return program;
}

function hash(x, y, time) {
  const value = Math.sin(x * 127.1 + y * 311.7 + time * 74.7) * 43758.5453;
  return value - Math.floor(value);
}

export function mountShader(canvas) {
  let activeCanvas = canvas;
  let gl = null;
  let program = null;
  let buffer = null;
  let fallbackContext = null;
  let width = 0;
  let height = 0;
  let ratio = 1;
  let accent = parseHex(getComputedStyle(document.documentElement).getPropertyValue('--blue').trim() || '#2563eb');
  let frame = 0;
  let lastFrame = 0;
  let elapsed = 0;
  let running = false;
  let destroyed = false;
  let reducedMotion = window.matchMedia(REDUCED_MOTION);
  let uniforms = null;
  let observer = null;

  function onContextLost(event) {
    event.preventDefault();
    stop();
  }

  function onContextRestored() {
    try {
      initializeGL();
      resize();
      start();
    } catch {
      swapToFallback();
    }
  }

  function watchCanvas() {
    activeCanvas.addEventListener('webglcontextlost', onContextLost);
    activeCanvas.addEventListener('webglcontextrestored', onContextRestored);
  }

  function resize() {
    if (destroyed) return;
    ratio = Math.min(window.devicePixelRatio || 1, 2);
    width = Math.max(1, Math.round(activeCanvas.clientWidth * ratio));
    height = Math.max(1, Math.round(activeCanvas.clientHeight * ratio));
    if (activeCanvas.width !== width || activeCanvas.height !== height) {
      activeCanvas.width = width;
      activeCanvas.height = height;
    }
    if (gl) gl.viewport(0, 0, width, height);
    draw(elapsed);
  }

  function drawFallback(time) {
    if (!fallbackContext || width < 1 || height < 1) return;
    const cellSize = PIXEL_SIZE * ratio;
    fallbackContext.clearRect(0, 0, width, height);
    fallbackContext.fillStyle = '#000000';
    fallbackContext.fillRect(0, 0, width, height);
    const columns = Math.ceil(width / cellSize);
    const rows = Math.ceil(height / cellSize);
    for (let row = 0; row < rows; row += 1) {
      for (let column = 0; column < columns; column += 1) {
        const u = (column + 0.5) / columns;
        const v = (row + 0.5) / rows;
        const diagonal = u * 0.56 + v * 0.72;
        const phase = (time * 0.09) % 1;
        const distance = Math.abs(((diagonal - phase + 0.5) % 1 + 1) % 1 - 0.5);
        const sweep = Math.exp(-distance * 18);
        const field = hash(column * 0.04, row * 0.04, -time * 0.1);
        const bands = Math.sin((v * 7 + u * 3 - time * 0.31) * Math.PI * 2) * 0.5 + 0.5;
        const energy = Math.min(0.78, Math.max(0.04, 0.075 + sweep * 0.36 + field * 0.16 + bands * 0.1));
        const level = 0.4 + Math.floor(energy * 6) / 6 * 0.58;
        const channels = accent.map((channel) => Math.round(channel * 255 * level));
        fallbackContext.fillStyle = `rgb(${channels[0]} ${channels[1]} ${channels[2]})`;
        fallbackContext.fillRect(column * cellSize, row * cellSize, cellSize, cellSize);
      }
    }
  }

  function draw(time) {
    if (destroyed) return;
    if (!gl || !program || !uniforms) {
      drawFallback(time);
      return;
    }
    gl.useProgram(program);
    gl.uniform2f(uniforms.resolution, width, height);
    gl.uniform1f(uniforms.time, time);
    gl.uniform1f(uniforms.pixelSize, PIXEL_SIZE * ratio);
    gl.uniform3f(uniforms.accent, accent[0], accent[1], accent[2]);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  function tick(timestamp) {
    frame = 0;
    if (destroyed || !running || document.hidden) return;
    const fpsLimit = gl ? MAX_FPS : FALLBACK_MAX_FPS;
    if (timestamp - lastFrame < 1000 / fpsLimit) {
      frame = requestAnimationFrame(tick);
      return;
    }
    elapsed = (timestamp - startTime) / 1000;
    lastFrame = timestamp;
    draw(elapsed);
    frame = requestAnimationFrame(tick);
  }

  let startTime = performance.now();

  function start() {
    if (destroyed || reducedMotion.matches || document.hidden || running) return;
    running = true;
    startTime = performance.now() - elapsed * 1000;
    lastFrame = 0;
    frame = requestAnimationFrame(tick);
  }

  function stop() {
    running = false;
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
  }

  function swapToFallback() {
    activeCanvas.removeEventListener('webglcontextlost', onContextLost);
    activeCanvas.removeEventListener('webglcontextrestored', onContextRestored);
    const replacement = activeCanvas.cloneNode(false);
    activeCanvas.replaceWith(replacement);
    activeCanvas = replacement;
    observer?.disconnect();
    observer?.observe(activeCanvas);
    watchCanvas();
    gl = null;
    program = null;
    buffer = null;
    uniforms = null;
    fallbackContext = activeCanvas.getContext('2d', { alpha: false });
    resize();
    start();
  }

  function initializeGL() {
    gl = activeCanvas.getContext('webgl2', {
      alpha: false,
      antialias: false,
      depth: false,
      powerPreference: 'low-power',
      preserveDrawingBuffer: false
    });
    if (!gl) {
      fallbackContext = activeCanvas.getContext('2d', { alpha: false });
      return;
    }

    program = createProgram(gl);
    buffer = gl.createBuffer();
    if (!buffer) throw new Error('Unable to create the shader buffer.');
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    uniforms = {
      resolution: gl.getUniformLocation(program, 'resolution'),
      time: gl.getUniformLocation(program, 'time'),
      pixelSize: gl.getUniformLocation(program, 'pixelSize'),
      accent: gl.getUniformLocation(program, 'accent')
    };
    gl.disable(gl.BLEND);
    gl.disable(gl.DEPTH_TEST);
    gl.clearColor(0, 0, 0, 1);
  }

  function onVisibilityChange() {
    if (document.hidden) stop();
    else start();
  }

  function onMotionChange() {
    if (reducedMotion.matches) stop();
    else start();
    draw(elapsed);
  }

  try {
    initializeGL();
  } catch {
    swapToFallback();
  }

  observer = new ResizeObserver(resize);
  observer.observe(activeCanvas);
  watchCanvas();
  window.addEventListener('resize', resize, { passive: true });
  document.addEventListener('visibilitychange', onVisibilityChange);
  reducedMotion.addEventListener('change', onMotionChange);
  resize();
  start();

  return {
    destroy() {
      if (destroyed) return;
      destroyed = true;
      stop();
      observer.disconnect();
      window.removeEventListener('resize', resize);
      document.removeEventListener('visibilitychange', onVisibilityChange);
      reducedMotion.removeEventListener('change', onMotionChange);
      if (gl && buffer) gl.deleteBuffer(buffer);
      if (gl && program) gl.deleteProgram(program);
    }
  };
}
