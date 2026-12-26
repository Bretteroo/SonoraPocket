<?php
// SPDX-License-Identifier: AGPL-3.0-only

// Sets the collector up, and checks that this computer can run it:
//
//   php bin/set-up.php              asks for the totals page's password, if
//                                   there is none yet
//   php bin/set-up.php --password   asks for a new one
//
// It can be run again at any time and leaves the totals as they are.

declare(strict_types=1);

if (PHP_SAPI !== 'cli') {
    exit(1);
}
require __DIR__ . '/../src/collector.php';
require __DIR__ . '/../src/countries.php';
require __DIR__ . '/../src/totals.php';

function stop(string $why): never
{
    fwrite(STDERR, "$why\n");
    exit(1);
}

/** Read a line without showing it, if there is a person typing it. */
function ask(string $question): string
{
    $typed = stream_isatty(STDIN);
    $hide = $typed && function_exists('shell_exec');
    echo $typed ? $question : '';
    $hide && shell_exec('stty -echo');
    $line = rtrim((string) fgets(STDIN), "\r\n");
    $hide && shell_exec('stty echo');
    echo $typed ? "\n" : '';
    return $line;
}

if (PHP_VERSION_ID < 80200) {
    stop('This is PHP ' . PHP_VERSION . '. The collector needs 8.2 or later.');
}
foreach (['sqlite3' => 'the totals', 'curl' => 'the daily job', 'zlib' => 'the country file'] as $extension => $for) {
    if (!extension_loaded($extension)) {
        stop("PHP lacks its $extension extension, which $for needs.");
    }
}

if (!is_file(SETTINGS)) {
    copy(HOME . '/settings.sample.php', SETTINGS) || stop('settings.php could not be written.');
    chmod(SETTINGS, 0600);
}
if (settings()['password'] === '' || in_array('--password', $argv, true)) {
    $password = ask('A password for the totals page, at least 12 characters: ');
    strlen($password) >= 12 || stop('That is too short. Nothing was changed.');
    if (stream_isatty(STDIN) && ask('Once more: ') !== $password) {
        stop('The two are not the same. Nothing was changed.');
    }
    $line = "    'password' => '" . password_hash($password, PASSWORD_DEFAULT) . "',";
    $text = preg_replace_callback("/^    'password' => '.*',$/m", static fn (): string => $line, (string) file_get_contents(SETTINGS), 1, $changed);
    $changed === 1 || stop("settings.php has no line 'password' => '' to put it in.");
    file_put_contents(SETTINGS, $text);
    echo "The password is kept in settings.php, as a hash.\n";
}

$folder = settings()['data'];
is_dir($folder) || mkdir($folder, 0700, true) || stop("$folder could not be made.");
chmod($folder, 0700);
$totals = new Totals($folder);

// Two reports at once count only if one waits for the other, which takes a
// file system whose locks work.
$first = new SQLite3("$folder/totals.sqlite");
$second = new SQLite3("$folder/totals.sqlite");
$first->exec('BEGIN IMMEDIATE');
if (@$second->exec('BEGIN IMMEDIATE')) {
    stop("Files in $folder cannot be locked, so reports could be lost. Give another folder under 'data' in settings.php.");
}
$first->exec('ROLLBACK');

echo 'PHP ', PHP_VERSION, ' and SQLite ', SQLite3::version()['versionString'], " are fine, and the totals are in $folder.\n";
echo is_file("$folder/" . COUNTRIES) ? "The country file is there.\n" : "There is no country file yet. Run bin/daily.php once, now, to fetch it.\n";
