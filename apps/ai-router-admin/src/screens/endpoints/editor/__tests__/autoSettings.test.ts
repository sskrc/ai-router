import { describe, expect, it } from 'vitest';
import type { Checked } from '../../../../api/types';
import { SERVICE_KINDS, kindOf } from '../kinds';
import type { BackendRow } from '../kinds';
import { autoParts, autoPatch, autoStatus, autoTargets } from '../autoSettings';

// model-checks-2026-11-25.md: the model's one auto press sets the fields its trials decide.
const openai = kindOf(SERVICE_KINDS, 'openai');
const ollama = kindOf(SERVICE_KINDS, 'ollama');
const row: BackendRow = { service: 'openai', url: 'http://h:8080/v1', group: 'g', id: 'm', model: 'm' };
const checked: Checked = {
    thinking: { support: 'toggle', wire: 'reasoning_effort', in_content: false, checked_at: 10, tries: [] },
    effort: { wire: 'reasoning_effort', levels: ['low', 'high'], checked_at: 30, tries: [] },
    images: { supported: false, answer: 'refused', checked_at: 20 },
    context: { tokens: 32768, checked_at: 25 },
};

describe('the auto fetch of a model', () => {
    it('tries the parts its kind has fields for, the depths after the thinking', () => {
        expect(autoParts(openai)).toEqual(['thinking', 'effort', 'images', 'context']);
        expect(autoParts(ollama)).not.toContain('images');
    });

    it('sets each field from what was found, and empties those found to have nothing', () => {
        expect(autoPatch(autoTargets(row, openai, checked))).toEqual({
            patch: { thinking: 'toggle', thinking_wire: 'reasoning_effort', thinking_levels: ['low', 'high'], images: false, context_length: 32768 },
            drop: [],
        });
        const none: Checked = { ...checked, thinking: { ...checked.thinking!, support: 'none', wire: null } };
        expect(autoPatch(autoTargets(row, openai, none)).drop).toEqual(['thinking_wire', 'thinking_levels']);
        expect(autoTargets({ ...row, service: 'ollama' }, ollama, checked).context_length).toBeUndefined();
        // A server that lists its depths now: the field is left empty, to follow the list (sskrc/ai-router#20).
        const lists = { context_length: null, images: null, thinking: 'toggle' as const, tools: null, thinking_levels: ['low' as const, 'xhigh' as const] };
        expect(autoPatch(autoTargets(row, openai, checked, lists)).drop).toEqual(['thinking_levels']);
        expect(autoStatus(row, openai, checked, lists).state).toBe('fetched');
        expect(autoStatus({ ...row, thinking_levels: ['low', 'high'] }, openai, checked, lists).state).toBe('changed');
    });

    it('stands fetched while the fields hold what was found or are left empty, changed once one is set otherwise', () => {
        expect(autoStatus(row, openai, undefined)).toEqual({ state: 'never' });
        expect(autoStatus(row, openai, { ...checked, effort: null })).toEqual({ state: 'never' });
        expect(autoStatus(row, openai, checked)).toEqual({ state: 'fetched', at: 30 });
        const set = { ...row, ...autoPatch(autoTargets(row, openai, checked)).patch };
        expect(autoStatus(set, openai, checked).state).toBe('fetched');
        expect(autoStatus({ ...set, thinking_levels: ['low'] }, openai, checked).state).toBe('changed');
        expect(autoStatus({ ...set, context_length: 4096 }, openai, checked).state).toBe('changed');
        // A model that does not think has no depth to try.
        const none: Checked = { ...checked, effort: null, thinking: { ...checked.thinking!, support: 'none', wire: null } };
        expect(autoStatus(row, openai, none).state).toBe('fetched');
        expect(autoStatus({ ...row, thinking_levels: ['low'] }, openai, none).state).toBe('changed');
    });
});
