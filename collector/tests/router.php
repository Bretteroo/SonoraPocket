<?php
// SPDX-License-Identifier: AGPL-3.0-only

// Stands in front of the collector while run.php tests it with PHP's own
// server: a test can say which address a request comes from, and when. The
// collector itself takes neither from a request.

declare(strict_types=1);

$home = $_SERVER['DOCUMENT_ROOT'];
$_SERVER['REMOTE_ADDR'] = $_SERVER['HTTP_X_TEST_ADDRESS'] ?? $_SERVER['REMOTE_ADDR'];
if (isset($_SERVER['HTTP_X_TEST_TIME'])) {
    require "$home/../src/web.php";
    answer((int) $_SERVER['HTTP_X_TEST_TIME']);
} else {
    require "$home/index.php";
}
