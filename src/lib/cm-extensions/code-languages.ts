import {
  LanguageDescription,
  LRLanguage,
  LanguageSupport,
  StreamLanguage,
  type StreamParser,
} from '@codemirror/language';
import { languages } from '@codemirror/language-data';
import { styleTags, tags } from '@lezer/highlight';

const modifiers = new Set(
  'public private protected internal static readonly const abstract sealed override virtual partial async extern unsafe volatile required file scoped ref out in params'.split(
    ' '
  )
);
const builtInTypes = new Set(
  'void Array List Dictionary HashSet IEnumerable IEnumerator IDisposable Exception Action Func Task ValueTask'.split(
    ' '
  )
);

async function loadCSharp() {
  const { csharp } = await import('@codemirror/legacy-modes/mode/clike');
  const parser: StreamParser<unknown> = {
    ...csharp,
    token(stream, state) {
      const style = csharp.token(stream, state);
      const word = stream.current();
      if (style === 'keyword' && modifiers.has(word)) return 'qualifier';
      if (style === 'type' || (style === 'keyword' && word === 'void')) return 'type';
      if (style !== 'variable' && style !== 'def' && style !== 'builtin') return style;
      const before = stream.string.slice(0, stream.start);
      const after = stream.string.slice(stream.pos);
      if (/^\s*\[[\w.\s,]*$/.test(before)) return 'annotation';
      if (/^\s*(?:using|namespace)\s/.test(before)) return 'namespace';
      if (
        builtInTypes.has(word) ||
        /\b(?:class|struct|interface|enum|record|new|as|is)\s+(?:[\w]+\.)*$/.test(before)
      )
        return 'type';
      if (
        /^[A-Z]/.test(word) &&
        (/^\s*(?:\?\s*|\[[,\s]*\]\s*)*[\p{L}_@][\p{L}\p{N}_@]*/u.test(after) ||
          /^\s*</.test(after) ||
          /[<,]\s*$/.test(before))
      )
        return 'type';
      if (/^\s*\(/.test(after)) return 'variableName.function';
      if (/\.\s*$/.test(before)) return 'propertyName';
      return 'variable';
    },
  };
  return new LanguageSupport(StreamLanguage.define(parser));
}

interface SimpleGrammarSpec {
  keywords: string[];
  modifiers?: string[];
  types?: string[];
  atoms?: string[];
  builtins?: string[];
  lineComment?: string;
  blockComment?: [string, string];
  hashComment?: boolean;
  semicolonComment?: boolean;
  atAnnotation?: boolean;
  hashMacro?: boolean;
  singleQuoteStrings?: boolean;
  backtickStrings?: boolean;
  caseInsensitive?: boolean;
}

interface SimpleGrammarState {
  inBlockComment: boolean;
}

/** Lightweight, zero-dependency StreamParser builder for modern languages not shipped in @codemirror/language-data. */
function createSimpleStreamLanguage(spec: SimpleGrammarSpec): LanguageSupport {
  const norm = (value: string) => (spec.caseInsensitive ? value.toLowerCase() : value);
  const keywordSet = new Set(spec.keywords.map(norm));
  const modifierSet = new Set((spec.modifiers ?? []).map(norm));
  const typeSet = new Set((spec.types ?? []).map(norm));
  const atomSet = new Set((spec.atoms ?? ['true', 'false', 'null', 'nil', 'none']).map(norm));
  const builtinSet = new Set((spec.builtins ?? []).map(norm));
  const [blockStart, blockEnd] = spec.blockComment ?? ['', ''];

  const parser: StreamParser<SimpleGrammarState> = {
    startState: () => ({ inBlockComment: false }),
    token(stream, state) {
      if (state.inBlockComment) {
        if (blockEnd && stream.skipTo(blockEnd)) {
          stream.match(blockEnd);
          state.inBlockComment = false;
        } else {
          stream.skipToEnd();
        }
        return 'comment';
      }
      if (stream.eatSpace()) return null;

      if (blockStart && stream.match(blockStart)) {
        state.inBlockComment = true;
        if (blockEnd && stream.skipTo(blockEnd)) {
          stream.match(blockEnd);
          state.inBlockComment = false;
        } else {
          stream.skipToEnd();
        }
        return 'comment';
      }
      if (spec.lineComment && stream.match(spec.lineComment)) {
        stream.skipToEnd();
        return 'comment';
      }
      if (spec.hashComment && stream.peek() === '#') {
        stream.skipToEnd();
        return 'comment';
      }
      if (spec.semicolonComment && stream.peek() === ';') {
        stream.skipToEnd();
        return 'comment';
      }
      if (spec.hashMacro && stream.sol() && stream.match(/#[a-zA-Z_]\w*/)) {
        return 'meta';
      }
      if (spec.atAnnotation && stream.match(/@[a-zA-Z_][\w.]*/)) {
        return 'annotation';
      }

      const ch = stream.peek();
      if (
        ch === '"' ||
        (spec.singleQuoteStrings && ch === "'") ||
        (spec.backtickStrings && ch === '`')
      ) {
        const quote = stream.next();
        let escaped = false;
        while (!stream.eol()) {
          const next = stream.next();
          if (escaped) {
            escaped = false;
          } else if (next === '\\') {
            escaped = true;
          } else if (next === quote) {
            break;
          }
        }
        return 'string';
      }

      if (stream.match(/^0[xXoObB][0-9a-fA-F_]+/) || stream.match(/^\d[\d_]*(?:\.[\d_]+)?(?:[eE][+-]?\d+)?[fFuUlLhH]?/)) {
        return 'number';
      }

      if (stream.match(/^[a-zA-Z_][\w]*/)) {
        const raw = stream.current();
        const word = norm(raw);
        if (keywordSet.has(word)) return 'keyword';
        if (modifierSet.has(word)) return 'qualifier';
        if (typeSet.has(word)) return 'type';
        if (atomSet.has(word)) return 'atom';
        if (builtinSet.has(word)) return 'builtin';
        const after = stream.string.slice(stream.pos);
        const before = stream.string.slice(0, stream.start);
        if (/^\s*\(/.test(after)) return 'variableName.function';
        if (/\.\s*$/.test(before)) return 'propertyName';
        if (/^[A-Z][a-zA-Z0-9_]*$/.test(raw)) return 'type';
        return 'variable';
      }

      stream.next();
      return null;
    },
  };
  return new LanguageSupport(StreamLanguage.define(parser));
}

const languageRoles = {
  Java: {
    'MarkerAnnotation/Identifier NormalAnnotation/Identifier': tags.annotation,
    'ClassDeclaration/Definition InterfaceDeclaration/Definition EnumDeclaration/Definition':
      tags.definition(tags.typeName),
    'MethodDeclaration/Definition ConstructorDeclaration/Definition': tags.function(
      tags.definition(tags.variableName)
    ),
  },
  Rust: {
    'MacroInvocation/Identifier MacroDefinition/Identifier': tags.macroName,
    'MetaItem/Identifier Attribute/MetaItem/ParenthesizedTokens/Identifier': tags.annotation,
  },
  Python: {
    'Decorator/VariableName Decorator/MemberExpression/PropertyName': tags.annotation,
    'TypeDef/VariableName': tags.typeName,
  },
  'C++': { 'AttributeName/Identifier': tags.annotation },
};

const baseLanguages = languages.map((description) => {
  if (description.name === 'C#')
    return LanguageDescription.of({
      name: 'C#',
      alias: ['csharp', 'cs'],
      extensions: ['cs'],
      load: loadCSharp,
    });
  if (description.name === 'Shell')
    return LanguageDescription.of({
      name: 'Shell',
      alias: [...(description.alias ?? []), 'bash', 'zsh', 'fish', 'sh', 'shellscript'],
      extensions: [...(description.extensions ?? []), 'zsh', 'fish', 'bashrc', 'zshrc'],
      filename: description.filename,
      load: () => description.load(),
    });
  if (description.name === 'PowerShell')
    return LanguageDescription.of({
      name: 'PowerShell',
      alias: [...(description.alias ?? []), 'pwsh', 'ps1', 'powershell'],
      extensions: description.extensions,
      filename: description.filename,
      load: () => description.load(),
    });
  if (description.name === 'XML')
    return LanguageDescription.of({
      name: 'XML',
      alias: [...(description.alias ?? []), 'xaml', 'uxml', 'csproj', 'svg', 'plist'],
      extensions: [
        ...(description.extensions ?? []),
        'csproj',
        'fsproj',
        'vbproj',
        'props',
        'targets',
        'xaml',
        'uxml',
        'plist',
        'manifest',
        'resx',
      ],
      filename: description.filename,
      load: () => description.load(),
    });
  if (description.name === 'CSS')
    return LanguageDescription.of({
      name: 'CSS',
      alias: [...(description.alias ?? []), 'uss'],
      extensions: [...(description.extensions ?? []), 'uss'],
      filename: description.filename,
      load: () => description.load(),
    });
  if (description.name === 'YAML')
    return LanguageDescription.of({
      name: 'YAML',
      alias: [...(description.alias ?? []), 'unity', 'prefab', 'asset'],
      extensions: [
        ...(description.extensions ?? []),
        'unity',
        'prefab',
        'mat',
        'asset',
        'meta',
        'anim',
        'controller',
      ],
      filename: description.filename,
      load: () => description.load(),
    });
  const roles = languageRoles[description.name as keyof typeof languageRoles];
  if (!roles) return description;
  return LanguageDescription.of({
    name: description.name,
    alias: description.alias,
    extensions: description.extensions,
    filename: description.filename,
    load: async () => {
      const support = await description.load();
      if (!(support.language instanceof LRLanguage)) return support;
      return new LanguageSupport(
        support.language.configure({ props: [styleTags(roles)] }),
        support.support
      );
    },
  });
});

function loadFromExisting(name: string): () => Promise<LanguageSupport> {
  return async () => {
    const match = baseLanguages.find((lang) => lang.name === name);
    if (!match) {
      return createSimpleStreamLanguage({ keywords: [], lineComment: '//' });
    }
    return match.load();
  };
}

const extraLanguages: LanguageDescription[] = [
  LanguageDescription.of({
    name: 'HLSL',
    alias: ['hlsl', 'shaderlab', 'shader', 'cg', 'cginc', 'fx'],
    extensions: ['hlsl', 'hlsli', 'fx', 'shader', 'cginc', 'compute'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'if', 'else', 'for', 'while', 'do', 'switch', 'case', 'default', 'break', 'continue',
          'return', 'discard', 'struct', 'cbuffer', 'tbuffer', 'register', 'packoffset', 'technique',
          'pass', 'Shader', 'Properties', 'SubShader', 'Pass', 'Tags', 'HLSLPROGRAM', 'ENDHLSL',
          'CGPROGRAM', 'ENDCG', 'HLSLINCLUDE', 'CGINCLUDE', 'Fallback', 'Cull', 'ZWrite', 'ZTest', 'Blend',
        ],
        modifiers: [
          'in', 'out', 'inout', 'uniform', 'const', 'static', 'extern', 'shared', 'groupshared',
          'volatile', 'inline', 'precise', 'nointerpolation', 'linear', 'centroid', 'noperspective', 'sample',
        ],
        types: [
          'void', 'bool', 'int', 'uint', 'dword', 'half', 'float', 'double', 'min16float',
          'float2', 'float3', 'float4', 'float2x2', 'float3x3', 'float4x4',
          'half2', 'half3', 'half4', 'int2', 'int3', 'int4', 'uint2', 'uint3', 'uint4',
          'Texture2D', 'Texture3D', 'TextureCube', 'SamplerState', 'RWTexture2D', 'StructuredBuffer',
          'RWStructuredBuffer', 'sampler2D', 'samplerCUBE', 'fixed', 'fixed2', 'fixed3', 'fixed4',
        ],
        builtins: [
          'mul', 'dot', 'cross', 'normalize', 'length', 'distance', 'lerp', 'saturate', 'clamp',
          'step', 'smoothstep', 'pow', 'sqrt', 'rsqrt', 'abs', 'sin', 'cos', 'tan', 'min', 'max',
          'frac', 'floor', 'ceil', 'round', 'reflect', 'refract', 'tex2D', 'SAMPLE_TEXTURE2D',
        ],
        lineComment: '//',
        blockComment: ['/*', '*/'],
        hashMacro: true,
      }),
  }),
  LanguageDescription.of({
    name: 'GLSL',
    alias: ['glsl', 'vert', 'frag', 'comp', 'geom'],
    extensions: ['glsl', 'vert', 'frag', 'geom', 'tesc', 'tese', 'comp', 'vs', 'fs'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'if', 'else', 'for', 'while', 'do', 'switch', 'case', 'default', 'break', 'continue',
          'return', 'discard', 'struct', 'layout', 'precision', 'highp', 'mediump', 'lowp',
        ],
        modifiers: [
          'attribute', 'const', 'uniform', 'varying', 'buffer', 'shared', 'coherent', 'volatile',
          'restrict', 'readonly', 'writeonly', 'in', 'out', 'inout', 'flat', 'smooth', 'noperspective',
        ],
        types: [
          'void', 'bool', 'int', 'uint', 'float', 'double',
          'vec2', 'vec3', 'vec4', 'dvec2', 'dvec3', 'dvec4', 'bvec2', 'bvec3', 'bvec4',
          'ivec2', 'ivec3', 'ivec4', 'uvec2', 'uvec3', 'uvec4',
          'mat2', 'mat3', 'mat4', 'sampler2D', 'sampler3D', 'samplerCube', 'sampler2DShadow',
        ],
        builtins: [
          'gl_Position', 'gl_FragColor', 'gl_FragCoord', 'texture', 'texture2D', 'mix', 'clamp',
          'dot', 'cross', 'normalize', 'length', 'distance', 'reflect', 'refract', 'smoothstep', 'step',
        ],
        lineComment: '//',
        blockComment: ['/*', '*/'],
        hashMacro: true,
      }),
  }),
  LanguageDescription.of({
    name: 'WGSL',
    alias: ['wgsl'],
    extensions: ['wgsl'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'fn', 'let', 'var', 'const', 'override', 'struct', 'alias', 'return', 'if', 'else',
          'switch', 'case', 'default', 'loop', 'for', 'while', 'break', 'continue', 'discard', 'enable',
        ],
        modifiers: ['uniform', 'storage', 'workgroup', 'private', 'function', 'read', 'write', 'read_write'],
        types: [
          'bool', 'i32', 'u32', 'f32', 'f16', 'vec2', 'vec3', 'vec4', 'vec2f', 'vec3f', 'vec4f',
          'vec2u', 'vec3u', 'vec4u', 'vec2i', 'vec3i', 'vec4i', 'mat2x2', 'mat3x3', 'mat4x4',
          'mat4x4f', 'array', 'atomic', 'ptr', 'sampler', 'texture_2d', 'texture_storage_2d',
        ],
        lineComment: '//',
        blockComment: ['/*', '*/'],
        atAnnotation: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Zig',
    alias: ['zig'],
    extensions: ['zig', 'zon'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'const', 'var', 'fn', 'pub', 'return', 'if', 'else', 'switch', 'while', 'for', 'break',
          'continue', 'defer', 'errdefer', 'try', 'catch', 'orelse', 'struct', 'enum', 'union',
          'error', 'test', 'comptime', 'inline', 'extern', 'export', 'packed', 'and', 'or', 'unreachable',
        ],
        modifiers: ['pub', 'const', 'comptime', 'inline', 'extern', 'export', 'volatile', 'allowzero', 'noalias', 'async', 'await', 'suspend', 'resume'],
        types: [
          'void', 'bool', 'noreturn', 'type', 'anyerror', 'anytype', 'comptime_int', 'comptime_float',
          'i8', 'i16', 'i32', 'i64', 'i128', 'isize', 'u8', 'u16', 'u32', 'u64', 'u128', 'usize',
          'f16', 'f32', 'f64', 'f80', 'f128',
        ],
        atoms: ['true', 'false', 'null', 'undefined'],
        lineComment: '//',
        atAnnotation: true,
        singleQuoteStrings: true,
      }),
  }),
  LanguageDescription.of({
    name: 'GDScript',
    alias: ['gdscript', 'gd'],
    extensions: ['gd'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'func', 'var', 'const', 'class', 'class_name', 'extends', 'signal', 'enum', 'static',
          'return', 'if', 'elif', 'else', 'for', 'while', 'match', 'break', 'continue', 'pass',
          'in', 'is', 'as', 'and', 'or', 'not', 'await', 'yield', 'self', 'super', 'preload', 'load',
        ],
        types: [
          'void', 'bool', 'int', 'float', 'String', 'Vector2', 'Vector2i', 'Vector3', 'Vector3i',
          'Vector4', 'Color', 'Node', 'Node2D', 'Node3D', 'Control', 'Resource', 'Array', 'Dictionary',
          'PackedScene', 'Transform2D', 'Transform3D', 'Quaternion', 'Rect2', 'Basis', 'Signal', 'Callable',
        ],
        atoms: ['true', 'false', 'null', 'PI', 'TAU', 'INF', 'NAN'],
        hashComment: true,
        atAnnotation: true,
        singleQuoteStrings: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Elixir',
    alias: ['elixir', 'ex', 'exs'],
    extensions: ['ex', 'exs'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'def', 'defp', 'defmodule', 'defmacro', 'defmacrop', 'defstruct', 'defprotocol', 'defimpl',
          'do', 'end', 'fn', 'if', 'unless', 'else', 'case', 'cond', 'with', 'for', 'try', 'rescue',
          'catch', 'after', 'raise', 'alias', 'import', 'require', 'use', 'receive', 'when', 'and', 'or', 'not', 'in',
        ],
        atoms: ['true', 'false', 'nil'],
        hashComment: true,
        atAnnotation: true,
        singleQuoteStrings: true,
      }),
  }),
  LanguageDescription.of({
    name: 'GraphQL',
    alias: ['graphql', 'gql'],
    extensions: ['graphql', 'gql'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'query', 'mutation', 'subscription', 'fragment', 'on', 'type', 'interface', 'union',
          'enum', 'input', 'scalar', 'schema', 'extend', 'implements', 'directive', 'repeatable',
        ],
        types: ['ID', 'String', 'Int', 'Float', 'Boolean'],
        atoms: ['true', 'false', 'null'],
        hashComment: true,
        atAnnotation: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Terraform',
    alias: ['terraform', 'tf', 'hcl'],
    extensions: ['tf', 'tfvars', 'hcl'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'resource', 'data', 'variable', 'output', 'locals', 'module', 'provider', 'terraform',
          'backend', 'required_providers', 'lifecycle', 'dynamic', 'content', 'for_each', 'count',
          'for', 'in', 'if', 'else', 'endif',
        ],
        types: ['string', 'number', 'bool', 'list', 'set', 'map', 'object', 'tuple', 'any'],
        atoms: ['true', 'false', 'null'],
        lineComment: '//',
        blockComment: ['/*', '*/'],
        hashComment: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Nix',
    alias: ['nix'],
    extensions: ['nix'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: ['let', 'in', 'with', 'rec', 'inherit', 'if', 'then', 'else', 'assert', 'or', 'import'],
        builtins: ['builtins', 'derivation', 'fetchurl', 'fetchGit', 'map', 'filter', 'foldl', 'toString'],
        atoms: ['true', 'false', 'null'],
        hashComment: true,
        blockComment: ['/*', '*/'],
      }),
  }),
  LanguageDescription.of({
    name: 'Prisma',
    alias: ['prisma'],
    extensions: ['prisma'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: ['datasource', 'generator', 'model', 'enum', 'type', 'view'],
        types: ['String', 'Boolean', 'Int', 'BigInt', 'Float', 'Decimal', 'DateTime', 'Json', 'Bytes'],
        atoms: ['true', 'false', 'null'],
        lineComment: '//',
        atAnnotation: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Solidity',
    alias: ['solidity', 'sol'],
    extensions: ['sol'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'pragma', 'solidity', 'import', 'contract', 'interface', 'library', 'abstract', 'is',
          'struct', 'enum', 'event', 'error', 'modifier', 'function', 'constructor', 'fallback',
          'receive', 'returns', 'return', 'if', 'else', 'for', 'while', 'do', 'break', 'continue',
          'emit', 'revert', 'require', 'assert', 'new', 'delete', 'mapping', 'using', 'try', 'catch',
        ],
        modifiers: [
          'public', 'private', 'internal', 'external', 'pure', 'view', 'payable', 'memory',
          'storage', 'calldata', 'constant', 'immutable', 'virtual', 'override', 'indexed',
        ],
        types: [
          'bool', 'string', 'bytes', 'address', 'uint', 'int', 'uint8', 'uint16', 'uint32',
          'uint64', 'uint128', 'uint256', 'int8', 'int16', 'int32', 'int64', 'int128', 'int256', 'bytes32',
        ],
        lineComment: '//',
        blockComment: ['/*', '*/'],
        singleQuoteStrings: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Makefile',
    alias: ['makefile', 'make', 'mk', 'just', 'justfile'],
    extensions: ['mk', 'mak', 'just'],
    filename: /^(?:GNU)?[Mm]akefile$|^[Jj]ustfile$/,
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'ifeq', 'ifneq', 'ifdef', 'ifndef', 'else', 'endif', 'include', 'define', 'endef',
          'export', 'unexport', 'override', 'vpath', 'phony', 'PHONY', 'set', 'alias',
        ],
        builtins: ['shell', 'wildcard', 'patsubst', 'subst', 'dir', 'notdir', 'basename', 'foreach', 'call', 'eval'],
        hashComment: true,
        singleQuoteStrings: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Batch',
    alias: ['bat', 'batch', 'cmd', 'dos'],
    extensions: ['bat', 'cmd'],
    load: async () =>
      createSimpleStreamLanguage({
        keywords: [
          'echo', 'off', 'on', 'set', 'setlocal', 'endlocal', 'if', 'else', 'not', 'exist',
          'defined', 'for', 'in', 'do', 'goto', 'call', 'exit', 'pause', 'rem', 'cd', 'dir',
          'copy', 'move', 'del', 'mkdir', 'rmdir', 'start', 'cls', 'title', 'shift', 'errorlevel',
        ],
        lineComment: '::',
        caseInsensitive: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Dotenv',
    alias: ['dotenv', 'env', 'gitignore', 'editorconfig'],
    extensions: ['env', 'gitignore', 'dockerignore', 'editorconfig', 'gitattributes'],
    filename: /^\.(?:env(?:\..+)?|gitignore|dockerignore|editorconfig|gitattributes)$/,
    load: async () =>
      createSimpleStreamLanguage({
        keywords: ['export', 'root'],
        atoms: ['true', 'false', 'unset', 'lf', 'crlf', 'space', 'tab'],
        hashComment: true,
        semicolonComment: true,
        singleQuoteStrings: true,
      }),
  }),
  LanguageDescription.of({
    name: 'Svelte',
    alias: ['svelte'],
    extensions: ['svelte'],
    load: loadFromExisting('HTML'),
  }),
  LanguageDescription.of({
    name: 'Astro',
    alias: ['astro'],
    extensions: ['astro'],
    load: loadFromExisting('HTML'),
  }),
  LanguageDescription.of({
    name: 'JSONC',
    alias: ['jsonc', 'asmdef', 'asmref'],
    extensions: ['jsonc', 'asmdef', 'asmref'],
    load: loadFromExisting('JavaScript'),
  }),
];

/** Use the same language support for standalone files, previews and Markdown fences. */
export const codeLanguages: LanguageDescription[] = [...baseLanguages, ...extraLanguages];
