<?php
// SPDX-License-Identifier: AGPL-3.0-only

// The collector's settings. bin/set-up.php makes settings.php from this file.
// Keep settings.php to yourself: it is not part of the repository.

return [
    // The totals page's password, as a hash. bin/set-up.php fills it in.
    'password' => '',

    // true opens the totals page to anyone, with whatever fewer than five
    // players share put under "Other". The full page always needs the password.
    'public' => false,

    // Only if the daily job says that GitHub's limit was reached: a token
    // with no permissions at all (see the README).
    'github_token' => '',

    // Where the totals are kept, if not in the folder data beside this file.
    // It must never be a folder that is on the web.
    // 'data' => '/home/USERNAME/somewhere-else',
];
