/** The ids of a typed list: split at commas and white space, none twice. */
export const parseModelIds = (text: string): string[] => [...new Set(text.split(/[\s,、]+/).filter(Boolean))];
