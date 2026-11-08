import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import * as sdk from './index.js';

const HERE = fileURLToPath(new URL('..', import.meta.url));

// A `files` pattern (`*` within a name, `**` and a slash across directories) as a pattern of a path, and of what is under it.
const globOf = (glob: string): RegExp =>
  new RegExp(`^${glob.split('**/').map((part) => part.split('*').map((piece) => piece.replace(/[.+?^${}()|[\]\\]/g, '\\$&')).join('[^/]*')).join('(?:.*/)?')}(?:/|$)`);

const files = (dir: string): string[] =>
  readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });

describe('the package', () => {
  it('is the chat\'s SDK by name, with its two ways in', () => {
    const manifest = JSON.parse(readFileSync(join(HERE, 'package.json'), 'utf8')) as { name: string; exports: Record<string, unknown>; dependencies: Record<string, string> };
    expect(manifest.name).toBe('@sskrc/chat-sdk');
    expect(Object.keys(manifest.exports)).toEqual(['.', './mcp']);
    // Its types are the chat's own; it reads none of AI-Router's.
    expect(manifest.dependencies).toEqual({ '@sskrc/chat-types': 'workspace:*' });
  });

  it('carries in its tarball every file its `exports` name, and builds the ones it does not keep in the repository', () => {
    const manifest = JSON.parse(readFileSync(join(HERE, 'package.json'), 'utf8')) as { exports: Record<string, Record<string, string>>; files: string[]; scripts: Record<string, string> };
    const kept = manifest.files.filter((entry) => !entry.startsWith('!'));
    const left = manifest.files.filter((entry) => entry.startsWith('!')).map((entry) => globOf(entry.slice(1)));
    const shipped = (target: string) => {
      const path = target.replace(/^\.\//, '');
      return kept.some((entry) => path === entry || path.startsWith(`${entry}/`)) && !left.some((pattern) => pattern.test(path));
    };
    const targets = Object.values(manifest.exports).flatMap((conditions) => Object.values(conditions));
    expect(targets.filter((target) => !shipped(target))).toEqual([]);
    // The types are the sources, there now; what runs is built into `dist/` when the tarball is made (`prepack`, the build of `tsconfig.build.json`).
    expect(targets.filter((target) => target.startsWith('./src/') && !existsSync(join(HERE, target)))).toEqual([]);
    expect(targets.filter((target) => !target.startsWith('./src/') && !target.startsWith('./dist/'))).toEqual([]);
    expect(manifest.scripts.prepack).toBe('tsc -p tsconfig.build.json');
    expect((JSON.parse(readFileSync(join(HERE, 'tsconfig.build.json'), 'utf8')) as { compilerOptions: { outDir: string } }).compilerOptions.outDir).toBe('dist');
    // The tests and the fake server are not shipped.
    expect([shipped('./src/client.test.ts'), shipped('./src/testing/fakeChatServer.ts'), shipped('./src/client.ts')]).toEqual([false, false, true]);
  });

  it('says no name of the time it pointed at AI-Router, in its code or its README', () => {
    const said = [join(HERE, 'README.md'), join(HERE, 'package.json'), ...files(join(HERE, 'src'))]
      .filter((path) => !path.endsWith('package.test.ts'))
      .flatMap((path) =>
        readFileSync(path, 'utf8')
          .split('\n')
          // The record of the SDK's first form keeps its name (a file of docs/AI/prs/, which does not move).
          .map((line, at) => [`${path}:${at + 1}`, line.replaceAll('ai-router-sdk-2026-11-01.md', '')] as const)
          .filter(([, line]) => /@rag-system\/|ai-router-sdk|AiRouter|ai-router-types|air_/.test(line)),
      );
    expect(said).toEqual([]);
    expect(Object.keys(sdk).filter((name) => /router/i.test(name))).toEqual([]);
  });
});
