import sourceTheme from '../assets/file-types/vscode-seti.json';
import { fileExtension } from './fileCapabilities.generated';
interface Associations { file: string; fileNames: Record<string, string>; fileExtensions: Record<string, string>; languageIds: Record<string, string> }
interface Definition { fontCharacter: string; fontColor?: string }
const theme = sourceTheme as Associations & { light: Associations; iconDefinitions: Record<string, Definition> };
const types: Record<string, { label: string; language?: string }> = Object.create(null);
function define(extensions: string, label: string, language?: string) {
  for (const extension of extensions.split(' ')) types[extension] = { label, language };
}
define('md markdown', 'Markdown', 'markdown');
define('txt', 'Plain text');
define('cs', 'C#', 'csharp');
define('js mjs cjs', 'JavaScript', 'javascript');
define('jsx', 'JavaScript JSX', 'javascriptreact');
define('ts mts cts', 'TypeScript', 'typescript');
define('tsx', 'TypeScript TSX', 'typescriptreact');
define('c', 'C source', 'c');
define('h', 'C header', 'c');
define('cpp cc cxx', 'C++ source', 'cpp');
define('hpp hh hxx', 'C++ header', 'cpp');
define('rs', 'Rust', 'rust');
define('py pyw', 'Python', 'python');
define('java', 'Java', 'java');
define('kt kts', 'Kotlin', 'kotlin');
define('swift', 'Swift', 'swift');
define('dart', 'Dart', 'dart');
define('go', 'Go', 'go');
define('rb', 'Ruby', 'ruby');
define('php', 'PHP', 'php');
define('lua', 'Lua', 'lua');
define('r', 'R', 'r');
define('scala', 'Scala', 'scala');
define('hs', 'Haskell', 'haskell');
define('ex exs', 'Elixir', 'elixir');
define('zig', 'Zig', 'zig');
define('gd', 'GDScript', 'python');
define('hlsl hlsli shader cginc', 'HLSL shader', 'hlsl');
define('glsl vert frag comp', 'GLSL shader', 'glsl');
define('wgsl', 'WGSL shader', 'rust');
define('svelte', 'Svelte', 'svelte');
define('vue', 'Vue', 'vue');
define('astro', 'Astro', 'html');
define('graphql gql', 'GraphQL', 'graphql');
define('tf tfvars hcl', 'Terraform', 'terraform');
define('nix', 'Nix', 'nix');
define('prisma', 'Prisma', 'prisma');
define('sol', 'Solidity', 'solidity');
define('json jsonc asmdef', 'JSON', 'json');
define('yaml yml', 'YAML', 'yaml');
define('toml', 'TOML', 'properties');
define('xml csproj xaml uxml', 'XML', 'xml');
define('html htm', 'HTML', 'html');
define('css uss', 'CSS', 'css');
define('scss', 'SCSS', 'scss');
define('sass', 'Sass', 'sass');
define('less', 'Less', 'less');
define('sh bash zsh fish', 'Shell script', 'shellscript');
define('ps1 psm1 psd1', 'PowerShell', 'powershell');
define('bat cmd', 'Batch script', 'bat');
define('sql', 'SQL', 'sql');
define('diff patch', 'Diff patch', 'diff');
define('proto', 'Protocol Buffers', 'proto3');
define('cmake', 'CMake', 'cmake');
define('mk', 'Makefile', 'makefile');
define('env ini cfg conf config', 'Configuration', 'properties');
define('log', 'Log');
define('csv tsv', 'Delimited data');
define('png jpg jpeg gif webp bmp ico svg', 'Image');
define('zip rar 7z tar gz', 'Archive');
define('pdf', 'PDF document');
function lookup(values: Record<string, string>, key: string): string | undefined {
  return Object.prototype.hasOwnProperty.call(values, key) ? values[key] : undefined;
}
function resolveIcon(associations: Associations, name: string, language?: string): string | undefined {
  const filename = lookup(associations.fileNames, name);
  if (filename) return filename;
  for (let dot = name.indexOf('.'); dot >= 0; dot = name.indexOf('.', dot + 1)) {
    const icon = lookup(associations.fileExtensions, name.slice(dot + 1));
    if (icon) return icon;
  }
  return language ? lookup(associations.languageIds, language) : undefined;
}
export function fileTypePresentation(path: string) {
  const extension = fileExtension(path);
  const name = path.replace(/\\/g, '/').split('/').pop()?.toLowerCase() ?? '';
  const type = types[extension] ?? { label: extension ? `${extension.toUpperCase()} file` : 'File' };
  const id = resolveIcon(theme, name, type.language) ?? theme.file;
  const lightId = resolveIcon(theme.light, name, type.language) ?? (id === theme.file ? theme.light.file : id);
  const definition = theme.iconDefinitions[id] ?? theme.iconDefinitions[theme.file];
  const light = theme.iconDefinitions[lightId] ?? definition;
  return { label: type.label, icon: id.replace(/^_/, ''), extension,
    character: String.fromCodePoint(parseInt(definition.fontCharacter.slice(1), 16)),
    lightCharacter: String.fromCodePoint(parseInt(light.fontCharacter.slice(1), 16)),
    color: definition.fontColor ?? 'currentColor', lightColor: light.fontColor ?? 'currentColor' };
}
