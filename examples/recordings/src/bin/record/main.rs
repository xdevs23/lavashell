// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use clap::Parser;
use lavashell_example_recordings::{
    Error, Recording, RenderCpuTimes, keyboard, materials, music_player, taskbar,
};
use lavashell_example_support::{ExampleArguments, SizeArguments, ThemeChoice, exit_code};
use lavashell_materials_example::OutputArguments;
use std::{path::PathBuf, process::ExitCode};

const KEYBOARD: &str = "keyboard";
const TASKBAR: &str = "taskbar";
const MATERIALS: &str = "materials";
const MUSIC_PLAYER: &str = "music-player";

#[derive(Parser)]
enum RecordedExample {
    #[command(name = KEYBOARD)]
    Keyboard {
        #[command(flatten)]
        recording: Recording,
        #[arg(long, value_enum, default_value_t)]
        theme: ThemeChoice,
    },
    #[command(name = TASKBAR)]
    Taskbar {
        #[command(flatten)]
        recording: Recording,
        #[arg(long, value_enum, default_value_t)]
        theme: ThemeChoice,
        #[command(flatten)]
        size: SizeArguments,
    },
    #[command(name = MATERIALS)]
    Materials {
        #[command(flatten)]
        example: ExampleArguments,
        #[command(flatten)]
        output: OutputArguments,
        #[arg(long, value_name = "FILE")]
        screenshot: PathBuf,
    },
    #[command(name = MUSIC_PLAYER)]
    MusicPlayer {
        #[command(flatten)]
        example: ExampleArguments,
        #[command(flatten)]
        size: SizeArguments,
        #[arg(long, value_name = "FILE")]
        screenshot: PathBuf,
    },
}

fn main() -> ExitCode {
    let example = RecordedExample::parse();
    let recording = example.name();
    exit_code(record(example).map(|times| print!("{}", times.labelled(recording))))
}

impl RecordedExample {
    fn name(&self) -> &'static str {
        match self {
            Self::Keyboard { .. } => KEYBOARD,
            Self::Taskbar { .. } => TASKBAR,
            Self::Materials { .. } => MATERIALS,
            Self::MusicPlayer { .. } => MUSIC_PLAYER,
        }
    }
}

fn record(example: RecordedExample) -> Result<RenderCpuTimes, Error> {
    match example {
        RecordedExample::Keyboard { recording, theme } => keyboard::record(&recording, theme),
        RecordedExample::Taskbar {
            recording,
            theme,
            size,
        } => taskbar::record(&recording, size.size(), theme),
        RecordedExample::Materials {
            example,
            output,
            screenshot,
        } => materials::screenshot(&example, output, &screenshot),
        RecordedExample::MusicPlayer {
            example,
            size,
            screenshot,
        } => music_player::screenshot(&example, size.size(), &screenshot),
    }
}

#[cfg(test)]
mod tests;
