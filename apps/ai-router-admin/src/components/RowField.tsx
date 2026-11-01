import React from 'react';
import styles from './RowField.module.css';

/**
 * One field of a row: its name, the control, and one short sentence under it.
 * W asks for "項目ごとの短い説明" in place of today's one paragraph for the
 * whole table, so every field carries its own.
 */
const RowField: React.FC<{
    label: React.ReactNode;
    htmlFor?: string;
    hint?: React.ReactNode;
    /** Spans the whole row of the grid (the url, a list of models). */
    wide?: boolean;
    children: React.ReactNode;
}> = ({ label, htmlFor, hint, wide = false, children }) => (
    <div className={wide ? styles.fieldWide : styles.field}>
        <label className="ui-field-label" htmlFor={htmlFor}>{label}</label>
        {children}
        {hint && <div className="ui-field-hint">{hint}</div>}
    </div>
);

export default RowField;
