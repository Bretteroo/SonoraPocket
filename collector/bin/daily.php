<?php
// SPDX-License-Identifier: AGPL-3.0-only

// The daily job: keeps GitHub's download counts, brings the country file up to
// date when a new one is out, and puts the totals in order. It says nothing
// while all is well, so that a host that mails what a job prints mails only
// trouble.
//
//   php bin/daily.php             what the job runs
//   php bin/daily.php --say       the same, saying what it did

declare(strict_types=1);

if (PHP_SAPI !== 'cli') {
    exit(1);
}
require __DIR__ . '/../src/collector.php';
require __DIR__ . '/../src/countries.php';
require __DIR__ . '/../src/downloads.php';
require __DIR__ . '/../src/fetch.php';
require __DIR__ . '/../src/totals.php';

$say = in_array('--say', $argv, true);
$now = time();
$trouble = [];
try {
    $folder = settings()['data'];
    $token = settings()['github_token'];
} catch (Trouble $error) {
    fwrite(STDERR, $error->getMessage() . "\n");
    exit(1);
}
stop_at_errors();

foreach (apps() as $id => $app) {
    if (!isset($app['github'])) {
        continue;
    }
    try {
        $rows = github_downloads($app['github'], $token, static fn (string $url, array $headers): string => fetch($url, $headers) ?? throw new Trouble("there is nothing at $url"));
        (new Totals($folder))->keep_downloads($id, day_at($now), $rows);
        if ($say) {
            echo "$app[name]: GitHub's counts for ", count($rows), " files\n";
        }
    } catch (Throwable $error) {
        $trouble[] = "$app[name]'s downloads: " . in_words($error);
    }
}

try {
    refresh_countries($folder, $now, static fn (string $url, string $to): bool => fetch($url, to: $to) !== null);
    if ($say) {
        echo 'The country file is of ', countries_month(countries_db("$folder/" . COUNTRIES)), "\n";
    }
} catch (Throwable $error) {
    $trouble[] = 'the country file: ' . in_words($error);
}

try {
    (new Totals($folder))->rewrite();
} catch (Throwable $error) {
    $trouble[] = 'the totals: ' . in_words($error);
}

// What went wrong on the web since yesterday is told once.
$log = "$folder/errors.log";
if (is_file($log) && filesize($log) > 0) {
    $lines = file($log, FILE_IGNORE_NEW_LINES);
    $trouble[] = 'new lines in errors.log: ' . count($lines) . '. They are in errors.old.log now. The last of them:' . implode("\n  ", ['', ...array_slice($lines, -5)]);
    rename($log, "$folder/errors.old.log");
}

foreach ($trouble as $words) {
    fwrite(STDERR, "$words\n");
}
exit($trouble === [] ? 0 : 1);
