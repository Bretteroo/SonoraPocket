<?php
// SPDX-License-Identifier: AGPL-3.0-only

// The country an address is in, looked up in a file on this server. No
// address is sent anywhere or written down.
//
// The file is made from DB-IP's "IP to Country Lite", which comes out each
// month under the Creative Commons Attribution 4.0 license: the totals page
// has to link to DB-IP (https://db-ip.com). It is a list of ranges that
// follow one another without a gap, so the country of an address is that of
// the last range that begins at or before it.

declare(strict_types=1);

const COUNTRIES = 'countries.sqlite';
const COUNTRIES_FROM = 'https://download.db-ip.com/free/dbip-country-lite-%s.csv.gz';
/** DB-IP's own code for addresses that belong to no country. */
const NOWHERE = 'ZZ';
/** Months after which a file is too old to go by. */
const COUNTRIES_LAST = 3;

/** The two letters of an address's country. NOWHERE if it cannot be told, for whatever reason. */
function country_of(string $address, string $folder, int $now): string
{
    try {
        $packed = filter_var($address, FILTER_VALIDATE_IP) === false ? '' : inet_pton($address);
        // An IPv4 address can be written as an IPv6 one.
        if (strlen($packed) === 16 && str_starts_with($packed, str_repeat("\0", 10) . "\xff\xff")) {
            $packed = substr($packed, 12);
        }
        // One that is not the public Internet's is in no country, whatever
        // the file has for it. All of the public Internet's IPv6 addresses
        // begin with the bits 001.
        if ($packed === '' || filter_var(inet_ntop($packed), FILTER_VALIDATE_IP, FILTER_FLAG_GLOBAL_RANGE) === false || (strlen($packed) === 16 && ord($packed[0]) >> 5 !== 1)) {
            return NOWHERE;
        }
        $db = countries_db("$folder/" . COUNTRIES);
        if ($db === null || months_since(countries_month($db), $now) > COUNTRIES_LAST) {
            return NOWHERE;
        }
        $find = $db->prepare('SELECT country FROM ranges WHERE family = ? AND first <= ? ORDER BY first DESC LIMIT 1');
        $find->bindValue(1, strlen($packed), SQLITE3_INTEGER);
        $find->bindValue(2, $packed, SQLITE3_BLOB);
        $country = $find->execute()->fetchArray(SQLITE3_NUM)[0] ?? NOWHERE;
        return is_string($country) && preg_match('/^[A-Z]{2}$/D', $country) === 1 ? $country : NOWHERE;
    } catch (Throwable $error) {
        // A damaged file must not lose the report.
        error_log('the country file could not be read (' . $error::class . ')');
        return NOWHERE;
    }
}

function countries_db(string $file): ?SQLite3
{
    if (!is_file($file)) {
        return null;
    }
    $db = new SQLite3($file, SQLITE3_OPEN_READONLY);
    $db->enableExceptions(true);
    return $db;
}

/** The month a file is of, 2026-12. */
function countries_month(SQLite3 $db): string
{
    return (string) $db->querySingle('SELECT month FROM made');
}

function months_since(string $month, int $now): int
{
    $number = static fn (string $month): int => 12 * (int) substr($month, 0, 4) + (int) substr($month, 5, 2);
    return $number(gmdate('Y-m', $now)) - $number($month);
}

/**
 * Bring the file up to date, if there is a newer one. `$fetch` puts a URL's
 * contents into a file and says whether there were any.
 */
function refresh_countries(string $folder, int $now, callable $fetch): void
{
    $file = "$folder/" . COUNTRIES;
    try {
        $db = countries_db($file);
        $have = $db?->querySingle('PRAGMA quick_check(1)') === 'ok' ? countries_month($db) : '';
        $db?->close();
    } catch (Throwable) {
        $have = '';
    }
    $this_month = gmdate('Y-m', $now);
    // The month's file may not be out on its first days.
    foreach ([$this_month, gmdate('Y-m', start_of_day("$this_month-01") - 86400)] as $month) {
        if ($have >= $month) {
            return;
        }
        $download = "$folder/countries.csv.gz";
        try {
            if ($fetch(sprintf(COUNTRIES_FROM, $month), $download)) {
                make_countries($download, "$file.next", $month);
                rename("$file.next", $file);
                return;
            }
        } finally {
            remove($download, "$file.next");
        }
    }
    throw new Trouble("DB-IP has no country file for $this_month or the month before");
}

/** Make the file from DB-IP's: lines of a range's first address, its last, and its country. */
function make_countries(string $csv, string $file, string $month): void
{
    remove($file);
    $db = new SQLite3($file);
    $db->enableExceptions(true);
    // It is thrown away if anything goes wrong, so nothing need be undone.
    $db->exec('PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF');
    $db->exec('CREATE TABLE ranges (family INTEGER, first BLOB, country TEXT, PRIMARY KEY (family, first)) WITHOUT ROWID; CREATE TABLE made (month TEXT)');
    $db->exec('BEGIN');
    $insert = $db->prepare('INSERT INTO ranges VALUES (?, ?, ?)');
    $lines = gzopen($csv, 'rb');
    $before = [4 => '', 16 => ''];
    $rows = [4 => 0, 16 => 0];
    $country_before = [4 => '', 16 => ''];
    while (($line = gzgets($lines, 256)) !== false) {
        $part = explode(',', trim($line));
        $first = count($part) === 3 && preg_match('/^[A-Z]{2}$/D', $part[2]) === 1 ? inet_pton($part[0]) : false;
        $last = $first === false ? false : inet_pton($part[1]);
        $family = strlen((string) $first);
        if ($last === false || strlen($last) !== $family || $last < $first || $first <= $before[$family] && $rows[$family] > 0) {
            throw new Trouble('DB-IP\'s country file is not what it used to be');
        }
        $before[$family] = $last;
        $rows[$family]++;
        // Neighbors in one country are one range.
        if ($part[2] !== $country_before[$family]) {
            $country_before[$family] = $part[2];
            $insert->bindValue(1, $family, SQLITE3_INTEGER);
            $insert->bindValue(2, $first, SQLITE3_BLOB);
            $insert->bindValue(3, $part[2], SQLITE3_TEXT);
            $insert->execute();
        }
    }
    gzclose($lines);
    if (min($rows) < 10_000) {
        throw new Trouble('DB-IP\'s country file is much shorter than it used to be');
    }
    $made = $db->prepare('INSERT INTO made VALUES (?)');
    $made->bindValue(1, $month, SQLITE3_TEXT);
    $made->execute();
    $db->exec('COMMIT');
    $db->close();
}
