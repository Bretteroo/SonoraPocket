<?php
// SPDX-License-Identifier: AGPL-3.0-only

// Tests the collector on this computer, in a copy of its own:
//
//   php collector/tests/run.php
//
// Needs PHP 8.2 or later with sqlite3, curl, and zlib. Nothing is fetched
// from the network.

declare(strict_types=1);

$from = dirname(__DIR__);
$home = sys_get_temp_dir() . '/collector-test-' . getmypid();
mkdir($home, 0700);
foreach (['public', 'src', 'apps', 'bin', 'settings.sample.php'] as $part) {
    passthru('cp -r ' . escapeshellarg("$from/$part") . ' ' . escapeshellarg("$home/"));
}
define('DATA', "$home/data");
require "$home/src/web.php";
require "$home/src/fetch.php";

// ---- the tests' own tools ----

$tests = 0;
$failed = 0;

function test(string $what, callable $body): void
{
    global $tests, $failed;
    $tests++;
    try {
        $body();
        echo "ok    $what\n";
    } catch (Throwable $error) {
        $failed++;
        echo "FAIL  $what\n      ", str_replace("\n", "\n      ", $error->getMessage()), ' (', basename($error->getFile()), ':', $error->getLine(), ")\n";
    }
}

function same(mixed $got, mixed $wanted, string $about = ''): void
{
    if ($got !== $wanted) {
        $show = static fn (mixed $value): string => is_string($value) ? $value : json_encode($value, JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT);
        throw new Exception(trim("$about\ngot    {$show($got)}\nwanted {$show($wanted)}"));
    }
}

function truth(bool $is, string $about): void
{
    if (!$is) {
        throw new Exception($about);
    }
}

/** Ask the running collector. Returns the status, the body, and the headers. */
function ask_it(string $method, string $path, ?string $body = null, array $headers = []): array
{
    return ask_all([[$method, $path, $body, $headers]])[0];
}

/** Several requests at the same moment. */
function ask_all(array $requests): array
{
    $all = curl_multi_init();
    $asked = [];
    $came = [];
    foreach ($requests as $at => [$method, $path, $body, $headers]) {
        $curl = curl_init('http://127.0.0.1:' . PORT . $path);
        $came[$at] = [];
        if ($body !== null && preg_grep('/^Content-Type:/', $headers) === []) {
            $headers[] = 'Content-Type: application/json';
        }
        curl_setopt_array($curl, [
            CURLOPT_CUSTOMREQUEST => $method,
            CURLOPT_RETURNTRANSFER => true,
            CURLOPT_HTTPHEADER => ['Expect:', ...$headers],
            CURLOPT_HEADERFUNCTION => function ($curl, string $line) use (&$came, $at): int {
                if (str_contains($line, ':')) {
                    [$name, $value] = explode(':', $line, 2);
                    $came[$at][strtolower($name)] = trim($value);
                }
                return strlen($line);
            },
        ] + ($body === null ? [] : [CURLOPT_POSTFIELDS => $body]));
        curl_multi_add_handle($all, $curl);
        $asked[$at] = $curl;
    }
    do {
        curl_multi_exec($all, $running);
        curl_multi_select($all, 0.1);
    } while ($running > 0);
    return array_map(static fn (int $at): array => [curl_getinfo($asked[$at], CURLINFO_RESPONSE_CODE), (string) curl_multi_getcontent($asked[$at]), $came[$at]], array_keys($asked));
}

/** The report the app makes, with some of it changed. A null takes a field out. */
function report(array $changes = []): string
{
    static $made = null;
    $made ??= json_decode((string) file_get_contents(__DIR__ . '/pocket-report.json'), true);
    return json_encode(array_filter([...$made, ...$changes], static fn (mixed $value): bool => $value !== null));
}

function forget_all(): void
{
    remove(...glob(DATA . '/totals.sqlite*'), ...glob(DATA . '/errors*'));
}

/** Every total kept: "week field value" and how many. */
function everything(): array
{
    $rows = [];
    $all = (new SQLite3(DATA . '/totals.sqlite'))->query('SELECT week, field, value, count FROM totals');
    while ($row = $all->fetchArray(SQLITE3_NUM)) {
        $rows["$row[0] $row[1] $row[2]"] = $row[3];
    }
    return $rows;
}

function total(string $field, string $value, ?string $week = null): int
{
    return everything()[($week ?? week_at(time())) . " $field $value"] ?? 0;
}

/** Totals put straight into the file: week, field, value, how many. */
function put(array ...$rows): void
{
    new Totals(DATA);
    $db = new SQLite3(DATA . '/totals.sqlite');
    foreach ($rows as [$week, $field, $value, $count]) {
        $db->exec("INSERT INTO totals VALUES ('pocket', '$week', '$field', '$value', $count)");
    }
}

/** A made-up country file, shaped like DB-IP's: by the second number of an IPv4 address, and by the second part of an IPv6 one under 2a00. */
function make_csv(string $file, string $extra = ''): void
{
    $countries = ['US', 'DE', 'JP', 'GB', 'FR'];
    $out = gzopen($file, 'wb1');
    for ($block = 0; $block < 65536; $block++) {
        $first = ($block >> 8) . '.' . ($block & 255);
        gzwrite($out, "$first.0.0,$first.255.255,{$countries[($block & 255) % 5]}\n");
    }
    gzwrite($out, "::,29ff:ffff:ffff:ffff:ffff:ffff:ffff:ffff,ZZ\n");
    for ($block = 0; $block < 65536; $block++) {
        $first = '2a00:' . dechex($block);
        gzwrite($out, "$first::,$first:ffff:ffff:ffff:ffff:ffff:ffff,{$countries[$block % 5]}\n");
    }
    gzwrite($out, "2a01::,ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff,ZZ\n$extra");
    gzclose($out);
}

function run(string $command, string $typed = ''): array
{
    $process = proc_open($command, [['pipe', 'r'], ['pipe', 'w'], ['pipe', 'w']], $pipes);
    fwrite($pipes[0], $typed);
    fclose($pipes[0]);
    $said = stream_get_contents($pipes[1]) . stream_get_contents($pipes[2]);
    return [proc_close($process), $said];
}

/** The page as text, without its style. */
function page(string $path = '/', array $headers = [PASSWORD]): string
{
    [$status, $html] = ask_it('GET', $path, null, $headers);
    same($status, 200, $path);
    return trim(preg_replace('/\s+/', ' ', html_entity_decode(strip_tags(preg_replace(['~<style.*?</style>~s', '~<(td|th|text|p|h\d|tr|title)\b~'], ['', ' $0'], $html)), ENT_QUOTES)));
}

const PASSED = 'a made-up password';
define('PASSWORD', 'Authorization: Basic ' . base64_encode('anyone:' . PASSED));
const TESTED_FROM = ['81.3.4.5' => 'GB', '2a00:7:1234:5678::9' => 'JP'];

// ---- setting up ----

$php = escapeshellarg(PHP_BINARY);
$set_up = "$php " . escapeshellarg("$home/bin/set-up.php");

test('without settings, a report is not counted and the page says what to do', function () use ($home, $php): void {
    // The server is started here, and stays for the rest of the tests.
    global $server;
    $free = stream_socket_server('tcp://127.0.0.1:0');
    define('PORT', (int) substr(strrchr(stream_socket_get_name($free, false), ':'), 1));
    fclose($free);
    $server = proc_open("exec $php -S 127.0.0.1:" . PORT . ' -t ' . escapeshellarg("$home/public") . ' ' . escapeshellarg(__DIR__ . '/router.php'), [2 => ['file', "$home/server.log", 'w'], 1 => ['file', '/dev/null', 'w']], $pipes, null, ['PHP_CLI_SERVER_WORKERS' => '8'] + getenv());
    for ($left = 100; $left > 0 && !@fsockopen('127.0.0.1', PORT); $left--) {
        usleep(50_000);
    }
    [$status, $body] = ask_it('POST', '/v1/report', report());
    same([$status, json_decode($body, true)['counted']], [503, false]);
    same(ask_it('GET', '/')[0], 503);
});

test('setting up makes the settings and the totals, and leaves both alone after that', function () use ($home, $set_up): void {
    same(run($set_up, "short\n")[0], 1, 'a short password');
    same(ask_it('GET', '/')[0], 401, 'no password yet: nobody gets in');
    [$status, $said] = run($set_up, PASSED . "\n");
    same($status, 0, $said);
    truth(!str_contains(file_get_contents("$home/settings.php"), PASSED), 'the password is kept as a hash');
    same(substr(sprintf('%o', fileperms("$home/settings.php")), -3) . substr(sprintf('%o', fileperms(DATA)), -3), '600700');
    $settings = file_get_contents("$home/settings.php");
    put(['2027-W01', 'reports', '', 3]);
    same(run($set_up)[0], 0);
    same(file_get_contents("$home/settings.php"), $settings);
    same(everything(), ['2027-W01 reports ' => 3]);
    same(run("$set_up --password", "another password\n")[0], 0);
    truth(file_get_contents("$home/settings.php") !== $settings, 'a new password');
    file_put_contents("$home/settings.php", $settings);
});

make_csv("$home/countries.csv.gz");
make_countries("$home/countries.csv.gz", DATA . '/' . COUNTRIES, gmdate('Y-m'));

// ---- reports ----

test('a report made by the app is counted, once in each of its totals', function (): void {
    forget_all();
    [$status, $body] = ask_it('POST', '/v1/report', (string) file_get_contents(__DIR__ . '/pocket-report.json'));
    $week = week_at(time());
    same([$status, $body], [200, "{\"counted\":true,\"week\":\"$week\"}\n"]);
    $made = json_decode(report(), true);
    $wanted = ["$week reports " => 1, "$week country ZZ" => 1];
    foreach (array_diff_key($made, ['app' => 0]) as $field => $value) {
        foreach (is_array($value) ? $value : [is_bool($value) ? ($value ? 'yes' : 'no') : $value] as $one) {
            $wanted["$week $field $one"] = 1;
        }
    }
    $got = everything();
    ksort($got);
    ksort($wanted);
    same($got, $wanted);
});

test('reports add up, whatever each of them says', function (): void {
    forget_all();
    ask_it('POST', '/v1/report', report());
    ask_it('POST', '/v1/report', report(['style' => 'lava', 'used' => ['doom']]));
    ask_it('POST', '/v1/report', report(['style' => 'lava', 'used' => [], 'system' => null, 'sonos' => null, 'installed' => 'unknown', 'update_failed' => true]));
    same([total('reports', ''), total('style', 'lava'), total('style', 'running-neon'), total('used', 'doom'), total('used', 'lyrics')], [3, 2, 1, 2, 1]);
    same([total('system', LEFT_OUT), total('sonos', LEFT_OUT), total('installed', 'unknown'), total('update_failed', 'yes'), total('update_failed', 'no')], [1, 1, 1, 1, 2]);
});

test('reports at the same moment all count', function (): void {
    forget_all();
    $answers = ask_all(array_fill(0, 60, ['POST', '/v1/report', report(), []]));
    same(array_count_values(array_column($answers, 0)), [200 => 60]);
    same([total('reports', ''), total('model', 'y2'), total('used', 'doom')], [60, 60, 60]);
});

test('whatever is not a report the app could make is refused, and changes no total', function (): void {
    forget_all();
    $mark = 'zebra';
    $tomorrow = day_at(time() + 86400);
    $week = week_at(time());
    $bad = [
        'another method' => ['PUT', report(), [], 405],
        'a form' => ['POST', 'a=1', ['Content-Type: application/x-www-form-urlencoded'], 415],
        'text' => ['POST', report(), ['Content-Type: text/plain'], 415],
        'too long' => ['POST', report(['style' => str_repeat($mark, 500)]), [], 413],
        'nothing' => ['POST', '', [], 400],
        'not JSON' => ['POST', "{\"app\": $mark", [], 400],
        'a list' => ['POST', "[\"$mark\"]", [], 400],
        'a word' => ['POST', "\"$mark\"", [], 400],
        'too deep' => ['POST', '{"app":"pocket","used":[["doom"]]}', [], 400],
        'bytes that are no text' => ['POST', "{\"app\":\"\xff\xfe\"}", [], 400],
        'no app' => ['POST', report(['app' => null]), [], 422],
        'another app' => ['POST', report(['app' => $mark]), [], 422],
        'an app that is a path' => ['POST', report(['app' => '../apps/pocket']), [], 422],
        'an app that is a list' => ['POST', report(['app' => ['pocket']]), [], 422],
    ];
    foreach ([
        'another field' => [$mark => 1],
        'a field with a number for a name' => ['7' => 1],
        'no model' => ['model' => null],
        'no installation date' => ['installed' => null],
        'another model' => ['model' => $mark],
        'a model that is a number' => ['model' => 2],
        'a build of a developer' => ['version' => '0.0.5+20261213153000'],
        'a version with a line after it' => ['version' => "0.0.5\n"],
        'markup for a system' => ['system' => "<b>$mark</b>"],
        'a system too long' => ['system' => str_repeat('a', 49)],
        'a style in capitals' => ['style' => 'Zebra'],
        'yes in words' => ['style_changed' => 'yes'],
        'yes as a number' => ['update_failed' => 1],
        'another language' => ['language' => 'xx-XX'],
        'another Sonos system' => ['sonos' => 'S3'],
        'a day still to come' => ['installed' => $tomorrow],
        'a day before the first release' => ['installed' => '2026-12-17'],
        'a day there is not' => ['installed' => '2026-02-30'],
        'a day with a time' => ['installed' => '2026-12-23T10:00'],
        'a day in another order' => ['installed' => '23/12/2026'],
        'no word of the last report' => ['last_report' => null],
        'a last report this week' => ['last_report' => $week],
        'a last report still to come' => ['last_report' => week_after($week)],
        'a last report before the first release' => ['last_report' => '2026-W50'],
        'a week there is not' => ['last_report' => '2026-W54'],
        'a last report by its day' => ['last_report' => '2026-12-18'],
        'the other word for no value' => ['last_report' => 'unknown'],
        'no number of days' => ['days_used' => null],
        'more days than a week has' => ['days_used' => 8],
        'a number below nothing' => ['days_used' => -1],
        'part of a day' => ['days_used' => 2.5],
        'a number in a text' => ['days_used' => '3'],
        'yes for a number' => ['app_crashes' => true],
        'more of the battery than there is' => ['battery' => 101],
        'a number with its unit' => ['battery' => '12%'],
        'a number that has no other word' => ['app_crashes' => 'unknown'],
        'more crashes than are told' => ['backend_crashes' => 100],
        'another feature' => ['used' => ['doom', $mark]],
        'a feature twice' => ['used' => ['doom', 'doom']],
        'one feature, not in a list' => ['used' => 'doom'],
        'features by name' => ['used' => ['doom' => 'doom']],
        'a feature that is a number' => ['used' => [1]],
    ] as $what => $changes) {
        $bad[$what] = ['POST', report($changes), [], 422];
    }
    foreach ($bad as $what => [$method, $body, $headers, $wanted]) {
        [$status, $answer] = ask_it($method, '/v1/report', $body, $headers);
        same([$status, json_decode($answer, true)['counted'] ?? null], [$wanted, false], $what);
        truth(!str_contains($answer, $mark), "$what: the answer repeats what was sent: $answer");
    }
    same(ask_it('GET', '/v1/report')[0], 405);
    // All they leave is how many were refused, by the field at fault.
    $left = everything();
    same(array_filter(array_keys($left), static fn (string $row): bool => !str_contains($row, ' refused ')), []);
    same([total('refused', ''), total('refused', 'installed'), total('refused', 'used')], [2, 6, 5]);
    truth(!str_contains(file_get_contents(DATA . '/totals.sqlite'), $mark), 'something of a refused report is in the file');
    // A report that is fine still counts after all that.
    same(ask_it('POST', '/v1/report', report())[0], 200);
    same(total('reports', ''), 1);
});

test('what is no number, and the numbers at both ends, count as they are', function (): void {
    forget_all();
    $before = week_after(week_at(time()), -1);
    ask_it('POST', '/v1/report', report(['last_report' => 'none', 'days_used' => 0, 'battery' => 'unknown', 'app_crashes' => 0]));
    ask_it('POST', '/v1/report', report(['last_report' => $before, 'days_used' => 7, 'battery' => 100, 'app_crashes' => 99]));
    ask_it('POST', '/v1/report', report(['last_report' => '2026-W51', 'days_used' => 7, 'battery' => 0]));
    same([total('reports', ''), total('last_report', 'none'), total('days_used', '0'), total('days_used', '7')], [3, 1, 1, 2]);
    same([total('battery', 'unknown'), total('battery', '100'), total('battery', '0'), total('app_crashes', '0'), total('app_crashes', '99')], [1, 1, 1, 1, 1]);
    same(total('last_report', $before) + ($before === '2026-W51' ? 0 : total('last_report', '2026-W51')), 2);
});

test('made-up values fill up no more than their share', function (): void {
    forget_all();
    ask_it('POST', '/v1/report', report());
    ask_all(array_map(static fn (int $n): array => ['POST', '/v1/report', report(['version' => "9.9.$n"]), []], range(1, 60)));
    $versions = array_filter(everything(), static fn (string $row): bool => str_contains($row, ' version '), ARRAY_FILTER_USE_KEY);
    same([count($versions), total('version', OTHER), total('reports', '')], [41, 21, 61]);
    // A version that is there already goes on being counted by itself.
    ask_it('POST', '/v1/report', report());
    same(total('version', '0.0.5'), 2);
});

test('trying a report out counts nothing, and tells whether it could be', function (): void {
    forget_all();
    same(ask_it('POST', '/v1/try', report(), ['X-Test-Address: 81.3.4.5'])[1], '{"counted":false,"accepted":true,"country":"GB"}' . "\n");
    same(ask_it('POST', '/v1/try', report(['model' => 'other']))[0], 422);
    same(everything(), []);
    forget_all();
    mkdir(DATA . '/totals.sqlite');
    same(ask_it('POST', '/v1/try', report())[0], 503, 'the totals cannot be written');
    rmdir(DATA . '/totals.sqlite');
});

test('a report counts in the week it comes', function (): void {
    forget_all();
    // The last second of a Sunday, and the first of the Monday after it.
    $monday = start_of_day('2027-01-04');
    foreach ([$monday - 1 => '2026-W53', $monday => '2027-W01'] as $time => $week) {
        same(json_decode(ask_it('POST', '/v1/report', report(), ["X-Test-Time: $time"])[1], true)['week'], $week);
        same(total('reports', '', $week), 1);
    }
    same([week_at(start_of_week('2026-W53')), day_at(start_of_week('2026-W53')), week_after('2026-W53')], ['2026-W53', '2026-12-28', '2027-W01']);
    same(array_map(is_week(...), ['2026-W53', '2027-W53', '2027-W00', '2027-W1', "2027-W01\n"]), [true, false, false, false, false]);
});

// ---- countries, and the address ----

test('an address lands in its country, and one that says nothing in none', function (): void {
    forget_all();
    foreach ([...TESTED_FROM, '::ffff:81.3.4.5' => 'GB', '8.8.8.8' => 'GB', '2a00:0:ffff::1' => 'US',
        '127.0.0.1' => 'ZZ', '10.3.4.5' => 'ZZ', '192.168.3.5' => 'ZZ', '203.0.113.5' => 'ZZ', '::1' => 'ZZ', 'fe80::1' => 'ZZ', 'fec0::1' => 'ZZ', '2a01::1' => 'ZZ', 'nonsense' => 'ZZ', '' => 'ZZ'] as $address => $country) {
        same(country_of((string) $address, DATA, time()), $country, (string) $address);
    }
    foreach (TESTED_FROM as $address => $country) {
        same(ask_it('POST', '/v1/report', report(), ["X-Test-Address: $address"])[0], 200);
        same(total('country', $country), 1, $address);
    }
});

test('what a caller says of its own address is not believed', function (): void {
    forget_all();
    ask_it('POST', '/v1/report', report(), ['X-Forwarded-For: 81.3.4.5', 'X-Real-IP: 81.3.4.5', 'Forwarded: for=81.3.4.5', 'CF-Connecting-IP: 81.3.4.5', 'Client-IP: 81.3.4.5']);
    same([total('country', 'ZZ'), total('country', 'GB')], [1, 0]);
});

test('no country file, a damaged one, or an old one loses no report', function () use ($home): void {
    $file = DATA . '/' . COUNTRIES;
    $good = "$home/good.sqlite";
    rename($file, $good);
    $damaged = file_get_contents($good);
    $old = "$home/old.sqlite";
    make_countries("$home/countries.csv.gz", $old, gmdate('Y-m', time() - 200 * 86400));
    foreach (['none' => null, 'empty' => '', 'no database' => str_repeat('zebra', 5000), 'cut short' => substr($damaged, 0, 30_000), 'old' => file_get_contents($old)] as $what => $contents) {
        forget_all();
        remove($file);
        $contents === null || file_put_contents($file, $contents);
        [$status, $body] = ask_it('POST', '/v1/report', report(), ['X-Test-Address: 81.3.4.5']);
        same([$status, total('reports', ''), total('country', 'ZZ')], [200, 1, 1], "$what: $body");
    }
    remove($file);
    rename($good, $file);
});

test('the address is in nothing the collector keeps, whichever way a report goes', function () use ($home): void {
    forget_all();
    foreach (TESTED_FROM as $address => $country) {
        $from = ["X-Test-Address: $address"];
        same(ask_it('POST', '/v1/report', report(), $from)[0], 200);
        same(ask_it('POST', '/v1/report', report(['model' => 'other']), $from)[0], 422);
        same(ask_it('POST', '/v1/try', report(), $from)[0], 200);
        ask_it('GET', '/', null, $from);
        // Errors as well: the totals cannot be written, and then the
        // country file cannot be read.
        $db = DATA . '/totals.sqlite';
        rename($db, "$db.away");
        mkdir($db);
        same(ask_it('POST', '/v1/report', report(), $from)[0], 503);
        rmdir($db);
        rename("$db.away", $db);
        $countries = DATA . '/' . COUNTRIES;
        rename($countries, "$home/good.sqlite");
        file_put_contents($countries, 'zebra');
        same(ask_it('POST', '/v1/report', report(), $from)[0], 200);
        remove($countries);
        rename("$home/good.sqlite", $countries);
    }
    truth(count(file(DATA . '/errors.log')) >= 4, 'the errors were to be logged');
    $kept = array_diff(scandir(DATA), ['.', '..', COUNTRIES]);
    same(array_values($kept), ['errors.log', 'totals.sqlite']);
    foreach (array_keys(TESTED_FROM) as $address) {
        $marks = [$address, inet_pton($address), bin2hex(inet_pton($address)), strrev(inet_pton($address))];
        foreach (['md5', 'sha1', 'sha256', 'crc32b'] as $way) {
            array_push($marks, hash($way, $address), hash($way, $address, true), hash($way, inet_pton($address)));
        }
        foreach ($kept as $file) {
            foreach ($marks as $at => $mark) {
                truth(stripos(file_get_contents(DATA . "/$file"), $mark) === false, "mark $at of $address is in $file");
            }
        }
    }
});

test('no two things a report says are kept together', function (): void {
    forget_all();
    ask_it('POST', '/v1/report', report());
    $db = new SQLite3(DATA . '/totals.sqlite');
    $tables = [];
    $all = $db->query("SELECT name, sql FROM sqlite_master WHERE type = 'table'");
    while ($table = $all->fetchArray(SQLITE3_ASSOC)) {
        $columns = [];
        $info = $db->query("PRAGMA table_info($table[name])");
        while ($column = $info->fetchArray(SQLITE3_ASSOC)) {
            $columns[] = $column['name'];
        }
        $tables[$table['name']] = $columns;
        truth(str_contains($table['sql'], 'WITHOUT ROWID'), "$table[name] would show the order its rows came in");
    }
    same($tables, ['totals' => ['app', 'week', 'field', 'value', 'count'], 'downloads' => ['app', 'day', 'release', 'file', 'count']]);
    // Every row's value is the value of its own field and of no other's.
    $made = json_decode(report(), true);
    foreach (array_keys(everything()) as $row) {
        [, $field, $value] = explode(' ', $row, 3);
        foreach (array_diff_key($made, ['app' => 0, $field => 0]) as $other) {
            truth(!is_string($other) || !str_contains($value, $other), "the row \"$row\" has another field's value");
        }
    }
    // Different reports that come to the same totals leave the same file,
    // but for the counters of its own that SQLite keeps at the front.
    $files = [];
    foreach ([[['lava', 'S1'], ['neon', 'S2']], [['neon', 'S1'], ['lava', 'S2']]] as $reports) {
        forget_all();
        foreach ($reports as [$style, $sonos]) {
            same(ask_it('POST', '/v1/report', report(['style' => $style, 'sonos' => $sonos]))[0], 200);
        }
        (new Totals(DATA))->rewrite();
        same([total('style', 'lava'), total('sonos', 'S2'), total('reports', '')], [1, 1, 2]);
        $files[] = substr(file_get_contents(DATA . '/totals.sqlite'), 100);
    }
    truth($files[0] === $files[1], 'the file shows which totals came from one report');
});

// ---- the page ----

test('the page needs the password until it is made public', function () use ($home): void {
    forget_all();
    put([week_after(week_at(time()), -1), 'reports', '', 1]);
    foreach ([[], ['Authorization: Basic ' . base64_encode('anyone:wrong')], ['Authorization: Basic zebra'], ['Authorization: Bearer x']] as $headers) {
        foreach (['/', '/pocket', '/?full=1', '/pocket?week=2027-W01'] as $path) {
            [$status, $body, $sent] = ask_it('GET', $path, null, $headers);
            same([$status, isset($sent['www-authenticate']), str_contains($body, 'reported')], [401, true, false]);
        }
    }
    same(ask_it('GET', '/zebra')[0], 404);
    same(ask_it('GET', '/settings.php')[0], 404);
    [$status, $body, $sent] = ask_it('GET', '/', null, [PASSWORD]);
    same([$status, $sent['x-robots-tag'], $sent['cache-control']], [200, 'noindex', 'no-store']);
    // It loads nothing and runs nothing.
    truth(preg_match('~<(script|link|img|iframe|object|form)|\son\w+=|url\(|@import~i', $body) === 0, 'the page has more than text and drawings');
    truth(str_starts_with($sent['content-security-policy'], "default-src 'none'; style-src 'nonce-"), $sent['content-security-policy']);
    preg_match_all('~(?:src|href)="(?!/pocket)([^"]*)"~', $body, $links);
    same(array_values(array_unique($links[1])), ['https://db-ip.com'], 'the only address on it');
    $settings = file_get_contents("$home/settings.php");
    file_put_contents("$home/settings.php", str_replace("'public' => false", "'public' => true", $settings));
    // PHP may keep a file it has read for some seconds.
    for ($left = 50; $left > 0 && ask_it('GET', '/')[0] !== 200; $left--) {
        usleep(100_000);
    }
    same([ask_it('GET', '/')[0], ask_it('GET', '/?full=1')[0], ask_it('GET', '/?full=1', null, [PASSWORD])[0]], [200, 401, 200]);
    file_put_contents("$home/settings.php", $settings);
});

/** The page as it is at a time, without the web in between. */
function drawn(bool $public, int $now, ?string $week = null, ?string $by = null): string
{
    $html = (new Page(new Totals(DATA), apps(), 'pocket', $public, $public, $now, $week, $by))->html('n');
    return trim(preg_replace('/\s+/', ' ', html_entity_decode(strip_tags(preg_replace(['~<style.*?</style>~s', '~<(td|th|text|p|h\d|tr|title)\b~'], ['', ' $0'], $html)), ENT_QUOTES)));
}

function has(string $page, string ...$words): void
{
    foreach ($words as $word) {
        truth(str_contains($page, $word), "\"$word\" is not on the page: $page");
    }
}

function lacks(string $page, string ...$words): void
{
    foreach ($words as $word) {
        truth(!str_contains($page, $word), "\"$word\" is on the page");
    }
}

// Noon, in 2027-W10.
define('WEDNESDAY', start_of_day('2027-03-10') + 12 * 3600);

test('the headline is the latest full week, and weeks are never added together', function (): void {
    forget_all();
    put(['2027-W08', 'reports', '', 41], ['2027-W09', 'reports', '', 43], ['2027-W10', 'reports', '', 17],
        ['2027-W08', 'model', 'y2', 41], ['2027-W09', 'model', 'y2', 43], ['2027-W10', 'model', 'y2', 17]);
    same(week_at(WEDNESDAY), '2027-W10');
    $page = drawn(false, WEDNESDAY);
    has($page, 'Sonora Pocket usage 43 players reported in the latest full week, March 1 to 7, 2027.', "The week under way isn't over. It has 17 players so far.", 'March 8 to 14, 2027: 17 so far', 'Innioasis Y2 43 100%');
    lacks($page, '84', '101', '60 players');
    has(drawn(false, WEDNESDAY, '2027-W08'), 'The week of February 22 to 28, 2027 41 players reported.', 'Innioasis Y2 41 100%');
    has(drawn(false, WEDNESDAY, '2027-W10'), 'The week of March 8 to 14, 2027 17 players reported, which is not over.');
    // A week that nobody reported in, or that is no week, shows the latest.
    has(drawn(false, WEDNESDAY, '2031-W01'), 'The week of March 1 to 7, 2027 43');
    // Before the first full week, the one under way is all there is.
    forget_all();
    put(['2027-W10', 'reports', '', 2], ['2027-W10', 'model', 'y2', 2]);
    has(drawn(false, WEDNESDAY), '0 players reported in the latest full week', 'The week of March 8 to 14, 2027 2 players reported, which is not over.');
    forget_all();
    has(drawn(false, WEDNESDAY), '0 players reported in the latest full week', '0 players reported.');
});

test('the public page puts what fewer than five share under Other', function (): void {
    forget_all();
    put(['2027-W09', 'reports', '', 40], ['2027-W10', 'reports', '', 30],
        ['2027-W09', 'country', 'US', 30], ['2027-W09', 'country', 'DE', 5], ['2027-W09', 'country', 'JP', 4], ['2027-W09', 'country', 'ZZ', 1],
        ['2027-W09', 'version', '0.0.5', 38], ['2027-W09', 'version', '0.0.6', 2],
        ['2027-W09', 'update_failed', 'no', 37], ['2027-W09', 'update_failed', 'yes', 3],
        ['2027-W09', 'used', 'lyrics', 20], ['2027-W09', 'used', 'doom', 3], ['2027-W09', 'used', 'alarms', 4],
        ['2027-W09', 'refused', 'model', 9], ['2027-W10', 'country', 'FR', 30],
        ['2027-W09', 'installed', '2027-02-01', 6], ['2027-W09', 'installed', '2027-02-02', 3], ['2027-W09', 'installed', '2027-02-20', 4], ['2027-W09', 'installed', 'unknown', 2],
        ['2027-W08', 'installed', '2027-02-10', 9], ['2027-W09', 'installed', '2027-02-10', 1], ['2027-W10', 'installed', '2027-03-08', 12]);
    $private = drawn(false, WEDNESDAY);
    has($private, 'Germany 5 13%', 'Japan 4 10%', 'Unknown 1 3%', '0.0.6 2 5%', 'Yes 3 8%', 'Doom 3 8%', 'Refused', 'Model 9', 'February 15 to 21, 2027 4 of 4 100%', 'February 8 to 14, 2027 1 of 9 11%', 'March 8, 2027: 12', '2 players of that week had no day');
    $public = drawn(true, WEDNESDAY);
    has($public, 'United States 30 75%', 'Germany 5 13%', 'Other 5 13%', '0.0.5 38 95% Other 2 5%', 'No 37 93% Other 3 8%', 'Lyrics 20 50% Other under 5 each', 'February 1 to 7, 2027 9 of 9', 'February 8 to 14, 2027 under 5 of 9', 'Other under 5 each', 'February 1, 2027: 6', 'Days with fewer than 5 are left out. Together they have 7.');
    lacks($public, 'Japan', '0.0.6', 'Yes', 'Doom', 'Alarms', 'Refused', 'February 15 to 21, 2027 4', 'February 15 to 21, 2027 under', 'had no day', 'February 2, 2027 3', 'February 2, 2027: 3');
    // Nor does it show anything of the week under way but how many reported,
    // even to someone who asks for it.
    foreach ([null, '2027-W10'] as $week) {
        $public = drawn(true, WEDNESDAY, $week);
        has($public, 'It has 30 players so far.', 'The week of March 1 to 7, 2027 40');
        lacks($public, 'France', 'March 8, 2027: 12');
    }
    has(drawn(false, WEDNESDAY, '2027-W10'), 'France 30 100%');
});

test('numbers are told in ranges, and how many of the week before reported again', function (): void {
    forget_all();
    put(['2027-W08', 'reports', '', 50], ['2027-W09', 'reports', '', 60],
        ['2027-W09', 'last_report', '2027-W08', 45], ['2027-W09', 'last_report', '2027-W07', 3], ['2027-W09', 'last_report', '2027-W05', 2],
        ['2027-W09', 'last_report', '2027-W04', 1], ['2027-W09', 'last_report', '2026-W51', 1], ['2027-W09', 'last_report', 'none', 8],
        ['2027-W09', 'days_used', '7', 31], ['2027-W09', 'days_used', '0', 1], ['2027-W09', 'days_used', '2', 28],
        ['2027-W09', 'battery', 'unknown', 29], ['2027-W09', 'battery', '0', 1], ['2027-W09', 'battery', '9', 5], ['2027-W09', 'battery', '10', 12], ['2027-W09', 'battery', '14', 10], ['2027-W09', 'battery', '30', 2], ['2027-W09', 'battery', '100', 1],
        ['2027-W09', 'app_crashes', '0', 52], ['2027-W09', 'app_crashes', '1', 4], ['2027-W09', 'app_crashes', '3', 3], ['2027-W09', 'app_crashes', '99', 1]);
    has(drawn(false, WEDNESDAY),
        'Reported last The week before 45 75% 2 weeks before 3 5% 3 to 4 weeks before 2 3% 5 to 8 weeks before 1 2% 9 to 26 weeks before 1 2% Never before 8 13%',
        'Of the 50 players that reported the week before, 45 (90%) reported again.',
        'Days used in the last week 0 1 2% 2 28 47% 7 31 52%',
        'Battery per hour, screen on 0 to 4% 1 2% 5 to 9% 5 8% 10 to 14% 22 37% 30% or more 3 5% Not measured yet 29 48%',
        'App crashes in the last week 0 52 87% 1 4 7% 2 to 4 3 5% 20 or more 1 2%');
    has(drawn(true, WEDNESDAY),
        'Reported last The week before 45 75% Never before 8 13% Other 7 12%',
        'Of the 50 players that reported the week before, 45 (90%) reported again.',
        'Days used in the last week 2 28 47% 7 31 52% Other 1 2%',
        'Battery per hour, screen on 5 to 9% 5 8% 10 to 14% 22 37% Not measured yet 29 48% Other 4 7%',
        'App crashes in the last week 0 52 87% Other 8 13%');
    put(['2027-W10', 'reports', '', 4], ['2027-W10', 'last_report', '2027-W09', 3], ['2027-W10', 'last_report', 'none', 1]);
    has(drawn(false, WEDNESDAY, '2027-W10'), 'Of the 60 players that reported the week before, 3 (5%) reported again so far.');
    has(drawn(true, WEDNESDAY + 7 * 86400), 'Of the 60 players that reported the week before, fewer than 5 reported again.');
    // The first week of all has none before it.
    lacks(drawn(false, WEDNESDAY, '2027-W08'), 'reported again');
});

test('installations are told by date without counting a player twice, and how many still report', function (): void {
    forget_all();
    // Ten installed on one day: ten, eight, and then seven of them report,
    // and six in the week under way.
    foreach (['2027-W07' => 10, '2027-W08' => 8, '2027-W09' => 7, '2027-W10' => 6] as $week => $count) {
        put([$week, 'installed', '2027-02-16', $count], [$week, 'reports', '', $count]);
    }
    // Three installed the day after, one of whom was late to report.
    put(['2027-W07', 'installed', '2027-02-17', 2], ['2027-W08', 'installed', '2027-02-17', 3], ['2027-W09', 'installed', '2027-02-17', 3],
        // Gone since, and new this week.
        ['2027-W07', 'installed', '2027-01-20', 5], ['2027-W10', 'installed', '2027-03-09', 4]);
    $page = drawn(false, WEDNESDAY);
    has($page, 'February 16, 2027: 10', 'February 17, 2027: 3', 'January 20, 2027: 5', 'March 9, 2027: 4');
    // The most together in one week was 12, though the days' most are 10 and 3.
    has($page, 'February 15 to 21, 2027 10 of 12 83%', 'January 18 to 24, 2027 0 of 5 0%');
    lacks($page, 'March 8 to 14, 2027 4 of', 'March 8 to 14, 2027 0 of');
    has(drawn(false, WEDNESDAY, null, 'month'), 'February 2027 10 of 12 83%', 'January 2027 0 of 5 0%');
});

test('nothing on the page can be anything but text', function (): void {
    forget_all();
    put(['2027-W09', 'reports', '', 9], ['2027-W09', 'system', '<b>"x"&', 9], ['2027-W09', 'model', '<script>', 9]);
    $html = (new Page(new Totals(DATA), apps(), 'pocket', false, false, WEDNESDAY, null, null))->html('n');
    truth(str_contains($html, '&lt;b&gt;&quot;x&quot;&amp;') && !str_contains($html, '<b>"x"') && !str_contains($html, '<script'), 'a value is not escaped');
});

// ---- the daily job ----

test('GitHub\'s counts are kept for the files that matter, and added over releases but not over days', function (): void {
    forget_all();
    $github = apps()['pocket']['github'];
    $releases = static fn (array $counts): string => json_encode(array_map(static fn (string $tag, array $files): array => ['tag_name' => $tag, 'assets' => array_map(static fn (string $name, int $count): array => ['name' => $name, 'download_count' => $count], array_keys($files), $files)], array_keys($counts), $counts));
    $asked = [];
    $get = static function (string $url, array $headers) use (&$asked, $releases): string {
        $asked[] = [$url, $headers];
        return $releases(['v0.0.6' => ['sonora-pocket-y2-0.0.6.zip' => 4, 'sonora-pocket-y2-update-0.0.6.zip' => 30, 'notes.txt' => 99], 'v0.0.5' => ['sonora-pocket-y2-0.0.5.zip' => 6, 'sonora-pocket-y2-update-0.0.5.zip' => 20]]);
    };
    $rows = github_downloads($github, 'token', $get);
    same($rows, [['v0.0.6', 'sonora-pocket-y2-0.0.6.zip', 4], ['v0.0.6', 'sonora-pocket-y2-update-0.0.6.zip', 30], ['v0.0.5', 'sonora-pocket-y2-0.0.5.zip', 6], ['v0.0.5', 'sonora-pocket-y2-update-0.0.5.zip', 20]]);
    same($asked[0][0], 'https://api.github.com/repos/Bretteroo/SonoraPocket/releases?per_page=100&page=1');
    truth(in_array('Authorization: Bearer token', $asked[0][1], true), 'the token goes in a header');
    same(count($asked), 1);
    $totals = new Totals(DATA);
    same([kind_of($github, 'Sonora-Pocket-Y2-0.0.1.zip'), kind_of($github, 'sonora-pocket-y2-update-0.0.5.zip.sig')], [['y2', 'install'], null]);
    $totals->keep_downloads('pocket', '2027-03-01', [['v0.0.5', 'sonora-pocket-y2-0.0.5.zip', 5], ['v0.0.5', 'sonora-pocket-y2-update-0.0.5.zip', 20]]);
    $totals->keep_downloads('pocket', '2027-03-08', $rows);
    $totals->keep_downloads('pocket', '2027-03-08', $rows);
    // The first release's files are gone from GitHub: their count stays.
    $totals->keep_downloads('pocket', '2027-03-10', [['v0.0.6', 'sonora-pocket-y2-0.0.6.zip', 5], ['v0.0.6', 'sonora-pocket-y2-update-0.0.6.zip', 33]]);
    $sums = download_sums($github, $totals->downloads('pocket'));
    same($sums['y2'], ['install' => ['2027-03-01' => 5, '2027-03-08' => 10, '2027-03-10' => 11], 'update' => ['2027-03-01' => 20, '2027-03-08' => 50, '2027-03-10' => 53]]);
    same([rise($sums['y2']['update'], '2027-03-01', '2027-03-08'), rise($sums['y2']['update'], '2027-03-08', '2027-03-15'), rise($sums['y2']['update'], '2027-02-22', '2027-03-01')], [30, 3, null]);
    has(drawn(false, WEDNESDAY), 'First-install packages 11 6 Update packages 53 33', 'March 1 to 7, 2027: 30', 'March 8 to 14, 2027: 3 so far');
    try {
        github_downloads($github, '', static fn (): string => '{"message":"API rate limit exceeded"}');
        truth(false, 'an answer that is no list was taken');
    } catch (Trouble) {
    }
});

test('the country file is fetched when a newer one is out, and never replaced by a worse one', function () use ($home): void {
    $folder = "$home/refresh";
    mkdir($folder);
    $january = start_of_day('2027-01-02');
    $asked = [];
    // On the second of January, only December's is out.
    $fetch = static function (string $url, string $to) use (&$asked, $home): bool {
        $asked[] = substr($url, -14, 7);
        return !str_contains($url, '2027-01') && copy("$home/countries.csv.gz", $to);
    };
    $month = static fn (): string => countries_month(countries_db("$folder/" . COUNTRIES));
    refresh_countries($folder, $january, $fetch);
    same([$asked, $month(), array_values(array_diff(scandir($folder), ['.', '..']))], [['2027-01', '2026-12'], '2026-12', [COUNTRIES]]);
    refresh_countries($folder, $january + 86400, $fetch);
    same($asked, ['2027-01', '2026-12', '2027-01'], 'December\'s is not fetched again');
    same(country_of('81.3.4.5', $folder, $january), 'GB');
    // January's comes out, but broken in one way or another.
    $csv = gzfile("$home/countries.csv.gz");
    foreach (['short' => array_slice($csv, 0, 500), 'out of order' => [...array_slice($csv, 1), $csv[0]], 'other columns' => array_map(static fn (string $line): string => "x,$line", $csv), 'a page of HTML' => ['<html>']] as $what => $lines) {
        try {
            refresh_countries($folder, $january, static fn (string $url, string $to): bool => file_put_contents($to, gzencode(implode('', $lines))) !== false);
            truth(false, "$what: taken");
        } catch (Trouble | ErrorException $error) {
        }
        same([$month(), array_values(array_diff(scandir($folder), ['.', '..']))], ['2026-12', [COUNTRIES]], $what);
    }
    refresh_countries($folder, $january, static fn (string $url, string $to): bool => copy("$home/countries.csv.gz", $to));
    same($month(), '2027-01');
    refresh_countries($folder, $january, static fn (): bool => throw new Exception('asked again'));
    // A damaged file is fetched anew, whatever month it says it is of.
    $file = "$folder/" . COUNTRIES;
    file_put_contents($file, substr(file_get_contents($file), 0, 50_000));
    refresh_countries($folder, $january, static fn (string $url, string $to): bool => copy("$home/countries.csv.gz", $to));
    same([$month(), country_of('2a00:7::1', $folder, $january)], ['2027-01', 'JP']);
});

test('nothing went wrong on the web side besides', function () use ($home): void {
    $log = file_get_contents("$home/server.log");
    truth(preg_match('/PHP (Warning|Notice|Deprecated|Fatal|Parse)/', $log, $part, PREG_OFFSET_CAPTURE) === 0, substr($log, $part[0][1] ?? 0, 400));
});

// PHP 8.2's server leaves its workers running when it ends.
exec('pkill -P ' . proc_get_status($server)['pid']);
proc_terminate($server);
proc_close($server);
passthru('rm -rf ' . escapeshellarg($home));
echo "\n$tests tests, $failed failed\n";
exit($failed === 0 ? 0 : 1);
