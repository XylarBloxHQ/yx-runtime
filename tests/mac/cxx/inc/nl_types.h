typedef int nl_catd;
typedef int nl_item;

#define NL_CAT_LOCALE 1
#ifdef __cplusplus
extern "C"
#endif
{

nl_catd catopen(const char *, int);
char *catgets(nl_catd, int, int, const char *);
int catclose(nl_catd);
}
