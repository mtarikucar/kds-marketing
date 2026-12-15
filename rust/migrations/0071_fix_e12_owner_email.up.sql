-- One-off data fix: the owner of the "e12 wedding" workspace was registered with a mistyped
-- address, jeenakhuram@gmail.com; it is jeenakhurram@gmail.com (double r). `users.email` is the
-- only place an address is stored as a sign-in identity (sessions, memberships, password reset and
-- verification rows all point at the user's id), so changing that one column is the whole fix.
--
-- Touches exactly one row, and only when it can do so safely: the mistyped address must exist and
-- the corrected one must not already be taken by another user. Repeatable: once done (or when the
-- address is absent, as in every other database) it changes nothing. A user with no
-- `email_verifications` row counts as verified, so the owner can sign in at once; the old
-- password still works, and "forgot password" mails a link to the corrected address.
update users
set email = 'jeenakhurram@gmail.com'
where lower(email) = 'jeenakhuram@gmail.com'
  and not exists (
      select 1 from users other where lower(other.email) = 'jeenakhurram@gmail.com'
  );
