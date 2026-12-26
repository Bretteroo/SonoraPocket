<?php
// SPDX-License-Identifier: AGPL-3.0-only

// The totals, in one SQLite file. A report is not kept. It adds one to a
// total for each thing it says, and a total holds one thing and nothing else:
// no row has two fields of a report in it, or a time.
//
// The rows lie in the order of their names (WITHOUT ROWID), and the daily job
// writes the file anew in that order, so not even its bytes show which of
// them came into it together.

declare(strict_types=1);

/** The field that counts the reports themselves, and the one that counts refused ones by the field at fault. */
const REPORTS = 'reports';
const REFUSED = 'refused';
/** The field worked out here, from the address a report comes from. */
const COUNTRY = 'country';

final class Totals
{
    private readonly SQLite3 $db;

    public function __construct(string $folder)
    {
        $this->db = new SQLite3("$folder/totals.sqlite");
        $this->db->enableExceptions(true);
        // Two reports at the same moment: the second waits for the first.
        $this->db->busyTimeout(10_000);
        $this->db->exec(<<<'SQL'
            CREATE TABLE IF NOT EXISTS totals (
                app TEXT NOT NULL, week TEXT NOT NULL, field TEXT NOT NULL, value TEXT NOT NULL,
                count INTEGER NOT NULL,
                PRIMARY KEY (app, week, field, value)
            ) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS downloads (
                app TEXT NOT NULL, day TEXT NOT NULL, release TEXT NOT NULL, file TEXT NOT NULL,
                count INTEGER NOT NULL,
                PRIMARY KEY (app, day, release, file)
            ) WITHOUT ROWID;
            SQL);
    }

    /** Add one to each total, all of them or none. Without `$keep` it is done and then undone, to see whether it can be. */
    public function add(string $app, string $week, array $counts, array $fields = [], bool $keep = true): void
    {
        $this->db->exec('BEGIN IMMEDIATE');
        try {
            foreach ($counts as [$field, $value]) {
                // Anyone can send a report. This bounds how many different
                // values made-up ones can leave behind in a week.
                $most = $fields[$field]['most'] ?? PHP_INT_MAX;
                if ($most < PHP_INT_MAX && $this->count($app, $week, $field, $value) === 0 && count($this->of($app, $week, $field)) >= $most) {
                    $value = OTHER;
                }
                $this->run('INSERT INTO totals VALUES (?, ?, ?, ?, 1) ON CONFLICT DO UPDATE SET count = count + 1', $app, $week, $field, $value);
            }
            $this->db->exec($keep ? 'COMMIT' : 'ROLLBACK');
        } catch (Throwable $error) {
            $this->db->exec('ROLLBACK');
            throw $error;
        }
    }

    public function count(string $app, string $week, string $field, string $value): int
    {
        return $this->rows('SELECT count FROM totals WHERE app = ? AND week = ? AND field = ? AND value = ?', $app, $week, $field, $value)[0][0] ?? 0;
    }

    /** One field's totals in a week: each value and how many. */
    public function of(string $app, string $week, string $field): array
    {
        return array_column($this->rows('SELECT value, count FROM totals WHERE app = ? AND week = ? AND field = ?', $app, $week, $field), 1, 0);
    }

    /** One field's totals in every week: week, value, how many. */
    public function weekly(string $app, string $field): array
    {
        return $this->rows('SELECT week, value, count FROM totals WHERE app = ? AND field = ? ORDER BY week, value', $app, $field);
    }

    /** What GitHub's counters said on a day: rows of a release, a file, and its count. */
    public function keep_downloads(string $app, string $day, array $rows): void
    {
        $this->db->exec('BEGIN IMMEDIATE');
        try {
            foreach ($rows as [$release, $file, $count]) {
                $this->run('INSERT INTO downloads VALUES (?, ?, ?, ?, ?) ON CONFLICT DO UPDATE SET count = excluded.count', $app, $day, $release, $file, $count);
            }
            $this->db->exec('COMMIT');
        } catch (Throwable $error) {
            $this->db->exec('ROLLBACK');
            throw $error;
        }
    }

    /** Every count kept: day, release, file, count, oldest first. */
    public function downloads(string $app): array
    {
        return $this->rows('SELECT day, release, file, count FROM downloads WHERE app = ? ORDER BY day, release, file', $app);
    }

    /** Write the file anew, with its rows in order. */
    public function rewrite(): void
    {
        $this->db->exec('VACUUM');
    }

    private function run(string $sql, string|int ...$values): SQLite3Result
    {
        $statement = $this->db->prepare($sql);
        foreach ($values as $at => $value) {
            $statement->bindValue($at + 1, $value, is_int($value) ? SQLITE3_INTEGER : SQLITE3_TEXT);
        }
        return $statement->execute();
    }

    private function rows(string $sql, string|int ...$values): array
    {
        $result = $this->run($sql, ...$values);
        $rows = [];
        while ($row = $result->fetchArray(SQLITE3_NUM)) {
            $rows[] = $row;
        }
        return $rows;
    }
}
