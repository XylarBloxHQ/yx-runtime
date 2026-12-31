#include "far.h"

unsigned usleep(unsigned);

int main(int c, char **v) {
    for (int k = 0; k < 3; k++)
        ask(3478, 1);
    ask(3479, 0);
    game(atoi(v[1]), 0, 260);
    game(atoi(v[2]), 1, 260);
    game(atoi(v[3]), 0, 60);
    printf("far done\n");
    usleep(400000);
    return 0;
}
