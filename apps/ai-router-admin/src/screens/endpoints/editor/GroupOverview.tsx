import React from 'react';
import { Layers } from 'lucide-react';
import styles from './GroupOverview.module.css';

/**
 * The groups side by side, each with the rows in it.
 */
const GroupOverview: React.FC<{
    groups: { name: string; members: number[] }[];
    nameOf: (index: number) => string;
}> = ({ groups, nameOf }) => {
    if (!groups.length) return null;
    return (
        <ul className={styles.list}>
            {groups.map((group) => (
                <li key={group.name} className={styles.group}>
                    <span className={styles.groupName}><Layers size={14} aria-hidden="true" /> {group.name}</span>
                    <span className={styles.members}>{group.members.map(nameOf).join('・')}</span>
                </li>
            ))}
        </ul>
    );
};

export default GroupOverview;
