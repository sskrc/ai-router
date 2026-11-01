import { describe, expect, it } from 'vitest';
import { FILE_KINDS, FILE_KIND_EXTENSIONS, extensionOf, hasAnyKind, hasKind, kindsOf, suffixesOf } from '../fileExtensions';
import * as fileUtils from '../fileUtils';

describe('extensionOf', () => {
    it('lowercases the last dot segment', () => {
        expect(extensionOf('Photo.JPG')).toBe('jpg');
        expect(extensionOf('a.b.TAR.gz')).toBe('gz');
    });

    it('treats a name with no dot as having no extension', () => {
        // `'png'.split('.').pop()` is `'png'`, which used to make a file
        // literally named `png` an image. It is not one.
        expect(extensionOf('png')).toBe('');
        expect(extensionOf('Makefile')).toBe('');
        expect(fileUtils.isImageFile('png')).toBe(false);
    });

    it('still resolves a leading-dot name, which is a real case here', () => {
        // `.htaccess` is in the text extension list on purpose.
        expect(extensionOf('.htaccess')).toBe('htaccess');
        expect(fileUtils.isTextFile('.htaccess')).toBe(true);
    });

    it('returns nothing for empty input', () => {
        expect(extensionOf('')).toBe('');
        expect(extensionOf('.')).toBe('');
    });
});

describe('the kind table', () => {
    it('lists no extension twice inside one kind', () => {
        const duplicated: string[] = [];
        for (const kind of FILE_KINDS) {
            const seen = new Set<string>();
            for (const extension of FILE_KIND_EXTENSIONS[kind]) {
                if (seen.has(extension)) duplicated.push(`${kind}:${extension}`);
                seen.add(extension);
            }
        }
        expect(duplicated).toEqual([]);
    });

    // A compound suffix (`nii.gz`) is fine; an empty part, a leading or a
    // trailing dot is not.
    it('holds only lowercase extensions without empty parts', () => {
        const malformed: string[] = [];
        for (const kind of FILE_KINDS) {
            for (const extension of FILE_KIND_EXTENSIONS[kind]) {
                if (extension !== extension.toLowerCase() || extension.split('.').some((part) => !part)) {
                    malformed.push(`${kind}:${extension}`);
                }
            }
        }
        expect(malformed).toEqual([]);
    });

    it('matches every extension it lists', () => {
        const misses: string[] = [];
        for (const kind of FILE_KINDS) {
            for (const extension of FILE_KIND_EXTENSIONS[kind]) {
                if (!hasKind(`sample.${extension}`, kind)) misses.push(`${kind}:${extension}`);
            }
        }
        expect(misses).toEqual([]);
    });
});

describe('lookup helpers', () => {
    it('reports every kind claiming an extension', () => {
        // Overlap is normal and intentional: a .shader is a Unity asset, a
        // shader and plain text all at once.
        expect([...kindsOf('a.shader')].sort()).toEqual(['shader', 'text', 'unity']);
    });

    it('returns nothing for an unknown extension', () => {
        expect(kindsOf('a.zzzz').size).toBe(0);
        expect(hasKind('a.zzzz', 'text')).toBe(false);
    });

    it('matches any of several kinds', () => {
        expect(hasAnyKind('a.gpx', ['kml', 'gpx'])).toBe(true);
        expect(hasAnyKind('a.gpx', ['kml', 'kmz'])).toBe(false);
    });
});

describe('predicates that the table cannot express on its own', () => {
    it('separates .tar.gz (archive) from .gz (single gzipped file)', () => {
        expect(fileUtils.isArchiveFile('a.tar.gz')).toBe(true);
        expect(fileUtils.isGzipFile('a.tar.gz')).toBe(false);
        expect(fileUtils.isGzipFile('a.gz')).toBe(true);
        expect(fileUtils.isGzipFile('a.svgz')).toBe(true);
        expect(fileUtils.isArchiveFile('a.tar.bz2')).toBe(true);
        expect(fileUtils.isArchiveFile('a.zip')).toBe(true);
    });

    it('gives .nii.gz to NIfTI rather than the gzip viewer', () => {
        expect(fileUtils.isNiftiFile('brain.nii.gz')).toBe(true);
        expect(fileUtils.isNiftiFile('brain.NII')).toBe(true);
        expect(fileUtils.isGzipFile('brain.nii.gz')).toBe(false);
        expect(fileUtils.isNiftiFile('notes.gz')).toBe(false);
    });

    it('leaves the colliding extensions with their existing owners', () => {
        // Molecular XYZ and FITS `.fit` exist, but point clouds and Garmin FIT
        // had these first.
        expect(fileUtils.isMoleculeFile('a.xyz')).toBe(false);
        expect(fileUtils.is3DFile('a.xyz')).toBe(true);
        expect(fileUtils.isFitsFile('a.fit')).toBe(false);
        expect(fileUtils.isFitsFile('a.fits')).toBe(true);
    });

    it('accepts the compound ebook suffix', () => {
        expect(fileUtils.isEbookFile('book.fb2.zip')).toBe(true);
        expect(fileUtils.isEbookFile('book.fb2')).toBe(true);
        expect(fileUtils.isEbookFile('book.zip')).toBe(false);
    });

    it('accepts model files named by suffix or by exact basename', () => {
        expect(fileUtils.isModelFile('m.onnx')).toBe(true);
        expect(fileUtils.isModelFile('m.onnx.data')).toBe(true);
        expect(fileUtils.isModelFile('weights/pytorch_model.bin')).toBe(true);
        expect(fileUtils.isModelFile('m.safetensors.index.json')).toBe(true);
        // A plain .bin is deliberately not a model: too many things are .bin.
        expect(fileUtils.isModelFile('m.bin')).toBe(false);
    });

    it('keeps .bin out of the ROM detection', () => {
        expect(fileUtils.isRomFile('game.bin')).toBe(false);
        expect(fileUtils.isRomFile('game.nes')).toBe(true);
        expect(fileUtils.getRomSystem('game.nes')).toBe('fceumm');
        expect(fileUtils.isPotentiallyRom('game.bin')).toBe(true);
    });
});

// architecture-review-viewer-extensions-2026-10-18.md: a name is the kinds of
// its longest suffix the table knows, or of its whole name.
describe('compound suffixes and file names', () => {
    it('lists the suffixes longest first', () => {
        expect(suffixesOf('dir/brain.NII.gz')).toEqual(['nii.gz', 'gz']);
        expect(suffixesOf('.htaccess')).toEqual(['htaccess']);
        expect(suffixesOf('Makefile')).toEqual([]);
    });

    it('takes the longest suffix with a kind', () => {
        expect([...kindsOf('brain.nii.gz')]).toEqual(['nifti']);
        expect([...kindsOf('notes.txt.gz')]).toEqual(['gzip']);
        expect([...kindsOf('backup.tar.gz')]).toEqual(['archive']);
        expect([...kindsOf('book.fb2.zip')]).toEqual(['ebook']);
        expect(hasKind('jquery.min.js', 'text')).toBe(true);
        // A compound suffix names every kind it has: the index is JSON too.
        expect(hasKind('m.safetensors.index.json', 'model')).toBe(true);
        expect(hasKind('m.safetensors.index.json', 'text')).toBe(true);
    });

    it('lets a whole file name decide', () => {
        expect([...kindsOf('ckpt/pytorch_model.bin')]).toEqual(['model', 'binary']);
        expect(hasKind('other.bin', 'model')).toBe(false);
    });
});
