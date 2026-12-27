export const EXAMPLE = `18:36:00.987 DEBUG [exec-7] org.hibernate.SQL : select * from users where name=? and born<? limit ?
18:36:00.991  INFO [exec-2] c.e.api.Health    : ok
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [1] as [VARCHAR] - [O'Brien]
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [2] as [DATE] - [1990-05-24]
18:36:00.992 TRACE [exec-7] o.h.type.descriptor.sql.BasicBinder : binding parameter [3] as [INTEGER] - [10]
query: UPDATE "carts" SET "note" = $1, "paid" = $2 WHERE "id" = $3 -- PARAMETERS: ["why?",true,42]
query: DELETE FROM "sessions" WHERE "user_id" = $1 AND
`;
