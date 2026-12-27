import { FIGURE_FRAGMENT_SHADER, FIGURE_VERTEX_SHADER, SCENE_BYTE_LENGTH } from './figureShader';

function compileShader(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader {
  const shader = gl.createShader(type);
  if (!shader) throw new Error('Unable to create WebGL2 shader');
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    const log = gl.getShaderInfoLog(shader) || 'Unknown shader compile error';
    gl.deleteShader(shader);
    throw new Error(`Shader compile error: ${log}`);
  }
  return shader;
}

export class WebGLFigureRenderer {
  readonly gl: WebGL2RenderingContext;
  private readonly program: WebGLProgram;
  private readonly vao: WebGLVertexArrayObject;
  private readonly ubo: WebGLBuffer;
  private readonly uHeightLoc: WebGLUniformLocation | null;
  private width = 1;
  private height = 1;

  constructor(canvas: HTMLCanvasElement, preserveDrawingBuffer = false) {
    const gl = canvas.getContext('webgl2', {
      alpha: true,
      premultipliedAlpha: true,
      antialias: false,
      depth: false,
      stencil: false,
      preserveDrawingBuffer,
      powerPreference: 'low-power',
    });
    if (!gl) {
      throw new Error('WebGL2 is required to render Cat Cursor');
    }
    this.gl = gl;

    const vs = compileShader(gl, gl.VERTEX_SHADER, FIGURE_VERTEX_SHADER);
    const fs = compileShader(gl, gl.FRAGMENT_SHADER, FIGURE_FRAGMENT_SHADER);
    const program = gl.createProgram();
    if (!program) throw new Error('Unable to create WebGL2 program');
    gl.attachShader(program, vs);
    gl.attachShader(program, fs);
    gl.linkProgram(program);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      const log = gl.getProgramInfoLog(program) || 'Unknown link error';
      gl.deleteProgram(program);
      throw new Error(`Shader link error: ${log}`);
    }
    this.program = program;

    const blockIdx = gl.getUniformBlockIndex(program, 'SceneBlock');
    if (blockIdx === gl.INVALID_INDEX ||
        gl.getActiveUniformBlockParameter(program, blockIdx, gl.UNIFORM_BLOCK_DATA_SIZE) !== SCENE_BYTE_LENGTH) {
      gl.deleteProgram(program);
      throw new Error('Scene layout does not match the WebGL uniform buffer');
    }
    gl.uniformBlockBinding(program, blockIdx, 0);

    this.uHeightLoc = gl.getUniformLocation(program, 'u_height');

    const vao = gl.createVertexArray();
    if (!vao) throw new Error('Unable to create VAO');
    this.vao = vao;

    const ubo = gl.createBuffer();
    if (!ubo) throw new Error('Unable to create Scene UBO');
    this.ubo = ubo;
    gl.bindBuffer(gl.UNIFORM_BUFFER, ubo);
    gl.bufferData(gl.UNIFORM_BUFFER, SCENE_BYTE_LENGTH, gl.DYNAMIC_DRAW);
    gl.bindBufferBase(gl.UNIFORM_BUFFER, 0, ubo);

    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.disable(gl.DEPTH_TEST);
    gl.disable(gl.CULL_FACE);
  }

  resize(widthPx: number, heightPx: number) {
    const w = Math.max(1, Math.round(widthPx));
    const h = Math.max(1, Math.round(heightPx));
    if (this.width !== w || this.height !== h) {
      this.width = w;
      this.height = h;
      this.gl.canvas.width = w;
      this.gl.canvas.height = h;
      this.gl.viewport(0, 0, w, h);
    }
  }

  clear() {
    const gl = this.gl;
    gl.clearColor(0, 0, 0, 0);
    gl.clear(gl.COLOR_BUFFER_BIT);
  }

  drawScene(sceneBytes: Uint8Array) {
    const gl = this.gl;
    gl.useProgram(this.program);
    gl.bindVertexArray(this.vao);
    gl.uniform1f(this.uHeightLoc, this.height);

    gl.bindBuffer(gl.UNIFORM_BUFFER, this.ubo);
    gl.bufferSubData(gl.UNIFORM_BUFFER, 0, sceneBytes);
    gl.drawArrays(gl.TRIANGLES, 0, 6);
  }

  destroy() {
    const gl = this.gl;
    gl.deleteBuffer(this.ubo);
    gl.deleteVertexArray(this.vao);
    gl.deleteProgram(this.program);
  }
}
