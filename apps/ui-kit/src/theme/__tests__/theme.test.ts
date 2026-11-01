import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  applyTheme,
  isThemePreference,
  readStoredPreference,
  resolveTheme,
  systemTheme,
  THEME_STORAGE_KEY,
  watchSystemTheme,
  writeStoredPreference,
} from '../theme';

/**
 * The suite runs in the `node` environment, so window/document are stubbed per
 * test. That is deliberate: it also pins down what happens when the browser
 * denies storage or predates matchMedia, which is where this module's real
 * failure modes are.
 */
type StorageStub = { getItem?: () => string | null; setItem?: () => void };

/**
 * `device` models what the browser answers, not what we wish it would. 'none'
 * is the case the old one-sided check could not see: the feature is there but
 * neither query matches (legacy `no-preference`, or an engine that does not
 * implement it), which must not be mistaken for a device asking for dark.
 */
type Device = 'light' | 'dark' | 'none';

const stubWindow = (
  options: {
    stored?: string | null;
    storageThrows?: boolean;
    device?: Device;
    noMatchMedia?: boolean;
    matchMediaThrows?: boolean;
    legacyListeners?: boolean;
  } = {},
) => {
  const storage: StorageStub = options.storageThrows
    ? {
        getItem: () => {
          throw new Error('blocked');
        },
        setItem: () => {
          throw new Error('blocked');
        },
      }
    : {
        getItem: () => options.stored ?? null,
        setItem: vi.fn(),
      };

  const device = options.device ?? 'none';
  const lists: Record<string, MediaQueryStub> = {};

  const win: Record<string, unknown> = { localStorage: storage };
  if (!options.noMatchMedia) {
    win.matchMedia = (query: string) => {
      if (options.matchMediaThrows) throw new TypeError('bad query');
      const list: MediaQueryStub = {
        matches: device !== 'none' && query.includes(device),
        listeners: [],
      };
      if (options.legacyListeners) {
        // Safari 13 and older WebViews: only the deprecated pair exists, and
        // touching addEventListener on the list throws.
        list.addListener = vi.fn((fn: () => void) => list.listeners.push(fn));
        list.removeListener = vi.fn();
      } else {
        list.addEventListener = vi.fn((_: string, fn: () => void) => list.listeners.push(fn));
        list.removeEventListener = vi.fn();
      }
      lists[query] = list;
      return list;
    };
  }
  vi.stubGlobal('window', win);
  return { storage, lists };
};

type MediaQueryStub = {
  matches: boolean;
  listeners: Array<() => void>;
  addEventListener?: (type: string, fn: () => void) => void;
  removeEventListener?: (type: string, fn: () => void) => void;
  addListener?: (fn: () => void) => void;
  removeListener?: (fn: () => void) => void;
};

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('isThemePreference', () => {
  it('accepts the three known preferences', () => {
    expect(isThemePreference('system')).toBe(true);
    expect(isThemePreference('light')).toBe(true);
    expect(isThemePreference('dark')).toBe(true);
  });

  it('rejects anything else, including near-misses from an older build', () => {
    expect(isThemePreference('Dark')).toBe(false);
    expect(isThemePreference('auto')).toBe(false);
    expect(isThemePreference('')).toBe(false);
    expect(isThemePreference(null)).toBe(false);
    expect(isThemePreference(undefined)).toBe(false);
    expect(isThemePreference(0)).toBe(false);
  });
});

describe('readStoredPreference', () => {
  it('returns the stored preference', () => {
    stubWindow({ stored: 'light' });
    expect(readStoredPreference()).toBe('light');
  });

  it('falls back to system for an unrecognised value', () => {
    stubWindow({ stored: 'solarized' });
    expect(readStoredPreference()).toBe('system');
  });

  it('falls back to system when nothing is stored', () => {
    stubWindow({ stored: null });
    expect(readStoredPreference()).toBe('system');
  });

  it('falls back to system when storage itself throws', () => {
    stubWindow({ storageThrows: true });
    expect(readStoredPreference()).toBe('system');
  });
});

describe('writeStoredPreference', () => {
  it('writes under the shared storage key', () => {
    const { storage } = stubWindow();
    writeStoredPreference('dark');
    expect(storage.setItem).toHaveBeenCalledWith(THEME_STORAGE_KEY, 'dark');
  });

  it('swallows a storage failure rather than breaking the toggle', () => {
    stubWindow({ storageThrows: true });
    expect(() => writeStoredPreference('dark')).not.toThrow();
  });
});

describe('systemTheme', () => {
  it('reports light when the device prefers light', () => {
    stubWindow({ device: 'light' });
    expect(systemTheme()).toBe('light');
  });

  it('reports dark when the device prefers dark', () => {
    stubWindow({ device: 'dark' });
    expect(systemTheme()).toBe('dark');
  });

  it('falls back to dark when the device states no preference', () => {
    stubWindow({ device: 'none' });
    expect(systemTheme()).toBe('dark');
  });

  it('reports dark when matchMedia is unavailable', () => {
    stubWindow({ noMatchMedia: true });
    expect(systemTheme()).toBe('dark');
  });

  it('reports dark when matchMedia throws on the query', () => {
    stubWindow({ matchMediaThrows: true });
    expect(systemTheme()).toBe('dark');
  });

  it('asks the dark query, not just the inverse of light', () => {
    const { lists } = stubWindow({ device: 'dark' });
    systemTheme();
    expect(Object.keys(lists)).toContain('(prefers-color-scheme: dark)');
  });
});

describe('resolveTheme', () => {
  it('passes an explicit preference straight through, ignoring the OS', () => {
    stubWindow({ device: 'light' });
    expect(resolveTheme('dark')).toBe('dark');
    expect(resolveTheme('light')).toBe('light');
  });

  it('consults the OS only for system', () => {
    stubWindow({ device: 'light' });
    expect(resolveTheme('system')).toBe('light');
    stubWindow({ device: 'dark' });
    expect(resolveTheme('system')).toBe('dark');
  });
});

describe('watchSystemTheme', () => {
  it('notifies on a change to either query', () => {
    const onChange = vi.fn();
    const { lists } = stubWindow({ device: 'light' });
    watchSystemTheme(onChange);
    expect(Object.keys(lists).sort()).toEqual([
      '(prefers-color-scheme: dark)',
      '(prefers-color-scheme: light)',
    ]);
    Object.values(lists).forEach((list) => list.listeners.forEach((fn) => fn()));
    expect(onChange).toHaveBeenCalledTimes(2);
  });

  it('detaches both listeners', () => {
    const { lists } = stubWindow({ device: 'light' });
    watchSystemTheme(vi.fn())();
    Object.values(lists).forEach((list) => {
      expect(list.removeEventListener).toHaveBeenCalled();
    });
  });

  it('falls back to addListener where addEventListener is missing', () => {
    const onChange = vi.fn();
    const { lists } = stubWindow({ device: 'dark', legacyListeners: true });
    const stop = watchSystemTheme(onChange);
    Object.values(lists).forEach((list) => list.listeners.forEach((fn) => fn()));
    expect(onChange).toHaveBeenCalledTimes(2);
    stop();
    Object.values(lists).forEach((list) => {
      expect(list.removeListener).toHaveBeenCalled();
    });
  });

  it('degrades to a no-op unsubscribe without matchMedia', () => {
    stubWindow({ noMatchMedia: true });
    expect(() => watchSystemTheme(vi.fn())()).not.toThrow();
  });

  it('degrades to a no-op unsubscribe when matchMedia throws', () => {
    stubWindow({ matchMediaThrows: true });
    expect(() => watchSystemTheme(vi.fn())()).not.toThrow();
  });
});

describe('applyTheme', () => {
  it('stamps data-theme on the document element', () => {
    const dataset: Record<string, string> = {};
    vi.stubGlobal('document', { documentElement: { dataset } });
    applyTheme('light');
    expect(dataset.theme).toBe('light');
    applyTheme('dark');
    expect(dataset.theme).toBe('dark');
  });
});
